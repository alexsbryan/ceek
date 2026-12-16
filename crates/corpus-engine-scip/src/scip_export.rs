// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/corpus-engine-scip/src/scip_export.rs@4b029d3d0
//! Language-agnostic SCIP exporter dispatch.
//!
//! Detects which languages are present in a workspace, checks which SCIP
//! exporter binaries are available on PATH, runs them, and ingests the
//! results into a [`ScipGraph`](crate::scip_graph::ScipGraph).
//!
//! ## Adding a new language
//!
//! 1. Add an entry to [`all_exporters`].
//! 2. Ensure the SCIP exporter binary exists (e.g. `scip-go`).
//! 3. No other files change — the dispatch, parsing, and ingestion are
//!    all language-agnostic.

use std::collections::HashMap;
use std::path::Path;

use prost::Message;
use serde::Serialize;

use crate::cxx_names::{
    descriptors, is_scip_python_named_global, scip_python_module_name, CxxName, CxxNamer, Omission,
    Omissions, Suffix,
};
use crate::error::{Error, Result};
use crate::scip_graph::{ScipGraph, ScipRefRecord, ScipSymbolRecord};
use crate::scip_proto;
use crate::source_text::{holds_word, Extent, SourceText};

/// The scip-clang exporter's language id; its symbols are named by
/// [`crate::cxx_names`] (past upstream, 2026-12-04).
pub const CPP_LANGUAGE: &str = "cpp";

// ─── Exporter configuration ─────────────────────────────────

/// A language server that can export SCIP.
#[derive(Debug, Clone)]
pub struct ScipExporterConfig {
    pub language_id: &'static str,
    /// The command to invoke for SCIP export.
    pub command: &'static str,
    /// Arguments. `{output}` is replaced with the output path.
    /// `{config}` is replaced with a temp config file path (written from `config_json`).
    pub args: &'static [&'static str],
    /// File extensions this exporter covers.
    pub extensions: &'static [&'static str],
    /// Whether this exporter analyzes the whole workspace or per-file.
    pub workspace_level: bool,
    /// Install hint shown when the binary is missing.
    pub install_hint: &'static str,
    /// Optional JSON configuration written to a temp file before the export
    /// command runs. When set, `{config}` in `args` is replaced with the
    /// temp file path, which is deleted after the command completes.
    pub config_json: Option<&'static str>,
}

/// All supported SCIP exporters. Order matters: first match wins for a
/// given extension.
pub fn all_exporters() -> &'static [ScipExporterConfig] {
    &[
        ScipExporterConfig {
            language_id: "rust",
            command: "rust-analyzer",
            // `--config-path {config}` tells rust-analyzer to use all cargo features so
            // that feature-gated modules (e.g. `#[cfg(feature = "treesitter")]`) are
            // included in the SCIP output and visible to find_callers / find_callees.
            args: &[
                "scip",
                ".",
                "--config-path",
                "{config}",
                "--output",
                "{output}",
            ],
            extensions: &["rs"],
            workspace_level: true,
            install_hint: "Install via rustup: rustup component add rust-analyzer",
            config_json: Some(r#"{"cargo":{"features":"all"}}"#),
        },
        ScipExporterConfig {
            language_id: "go",
            command: "scip-go",
            args: &["--output", "{output}"],
            extensions: &["go"],
            workspace_level: true,
            // VERIFIED 2026-08-07 by running it. Two things the obvious
            // spelling gets wrong, and both fail rather than degrade:
            // the binary is under `/cmd/`, and upstream MOVED — the
            // module at `github.com/sourcegraph/scip-go` now declares
            // its own path as `github.com/scip-code/scip-go`, so a
            // `go install` of the old path dies with "module declares
            // its path as". The `~/go/bin` reminder is not padding
            // either: `go install` writes there and it is off PATH on a
            // default macOS shell, which looks exactly like the install
            // having failed.
            install_hint:
                "Install with: go install github.com/scip-code/scip-go/cmd/scip-go@latest \
                           (then ensure ~/go/bin is on PATH)",
            config_json: None,
        },
        ScipExporterConfig {
            language_id: "typescript",
            command: "scip-typescript",
            args: &["index", "--output", "{output}"],
            extensions: &["ts", "tsx", "js", "jsx"],
            workspace_level: true,
            install_hint: "Install with: npm install -g @sourcegraph/scip-typescript",
            config_json: None,
        },
        ScipExporterConfig {
            language_id: "python",
            command: "scip-python",
            args: &["index", ".", "--output", "{output}"],
            extensions: &["py"],
            workspace_level: true,
            // VERIFIED 2026-08-07: `pip install scip-python` fails with
            // "No matching distribution found" — despite the name, and
            // despite indexing Python, Sourcegraph publishes this one on
            // npm (@sourcegraph/scip-python 0.6.6), not PyPI.
            install_hint: "Install with: npm install -g @sourcegraph/scip-python",
            config_json: None,
        },
        ScipExporterConfig {
            language_id: "java",
            command: "scip-java",
            args: &["index", "--output", "{output}"],
            extensions: &["java"],
            workspace_level: true,
            install_hint: "See https://sourcegraph.github.io/scip-java/",
            config_json: None,
        },
        // Past upstream (corpus-engine-core, 2026-12-04, operator "Yes"): C
        // and C++, for llama.cpp. VERIFIED 2026-12-04 against `scip-clang
        // --help` (v0.4.3): `--compdb-path` and `--index-output-path`; run
        // from the project root, as its README requires. scip-clang reads a
        // compilation database, so `{compdb}` is each one [`find_compdbs`]
        // finds under the run dir (one run per configuration, merged); with
        // none there the language is skipped with that reason, never run
        // blind.
        ScipExporterConfig {
            language_id: CPP_LANGUAGE,
            command: "scip-clang",
            // `--show-compiler-diagnostics`: scip-clang counts a TU that
            // stops at a fatal error (a header not found) as indexed, and
            // writes what it read before stopping; its diagnostics are the
            // only record of that, so the export reads them
            // ([`compiler_diagnostics`]).
            args: &[
                "--compdb-path={compdb}",
                "--index-output-path={output}",
                "--show-compiler-diagnostics",
            ],
            extensions: &["c", "h", "cc", "cpp", "cxx", "hpp", "hh"],
            workspace_level: true,
            install_hint: "Download scip-clang from \
                           https://github.com/sourcegraph/scip-clang/releases and write a \
                           compile_commands.json (CMake: cmake -B build \
                           -DCMAKE_EXPORT_COMPILE_COMMANDS=ON)",
            config_json: None,
        },
    ]
}

/// Where an exporter whose args name `{compdb}` looks for compilation
/// databases, relative to the run dir: the root, and every build directory
/// directly under it (`build/`, `build-<name>/`).
pub const COMPDB_LOCATIONS: &str =
    "compile_commands.json, build/compile_commands.json or build-*/compile_commands.json";

/// Every compilation database under `run_dir`, each with the name of the
/// configuration it describes: `root` for `compile_commands.json` at the
/// root, else its build directory's name (`build`, `build-vulkan`). Sorted,
/// root first. Each is one configuration of the code: an export runs the
/// exporter once per configuration and merges them (2026-12-04).
pub fn find_compdbs(run_dir: &Path) -> Vec<(String, std::path::PathBuf)> {
    let mut found = Vec::new();
    let root = run_dir.join("compile_commands.json");
    if root.is_file() {
        found.push(("root".to_string(), root));
    }
    let mut builds: Vec<(String, std::path::PathBuf)> = std::fs::read_dir(run_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_string();
            let compdb = entry.path().join("compile_commands.json");
            ((name == "build" || name.starts_with("build-")) && compdb.is_file())
                .then_some((name, compdb))
        })
        .collect();
    builds.sort();
    found.extend(builds);
    found
}

/// Which configurations of the code an export read, and which files each
/// compiled (2026-12-04). An answer drawn from the graph covers exactly the
/// files some configuration compiled; `uncovered` names the rest.
#[derive(Debug, Default, Clone, Serialize)]
pub struct Coverage {
    pub configurations: Vec<ConfigurationCoverage>,
    /// Tracked files with the exporter's extensions that no configuration
    /// compiled (headers included). `None` when the tracked files could not
    /// be listed; `uncovered_error` then says why.
    pub uncovered: Option<Vec<String>>,
    pub uncovered_error: Option<String>,
}

/// One configuration's part of an export.
#[derive(Debug, Default, Clone, Serialize)]
pub struct ConfigurationCoverage {
    /// `root`, `build`, `build-vulkan`, ...
    pub name: String,
    pub language: String,
    /// The compilation database, relative to the run dir.
    pub compile_commands: String,
    pub translation_units: usize,
    /// Files this configuration's index holds (generated files excluded):
    /// the `file_coverage` table, not the `scip_meta` record.
    #[serde(skip)]
    pub files: std::collections::BTreeSet<String>,
    pub file_count: usize,
    /// Rows this configuration added, and rows it held that an earlier
    /// configuration already had at the same address.
    pub symbols_added: usize,
    pub refs_added: usize,
    pub symbols_collapsed: usize,
    pub refs_collapsed: usize,
    /// scip-clang's compiler diagnostics for this configuration
    /// ([`compiler_diagnostics`]): a TU stopped by a fatal error is in the
    /// index only up to where it stopped.
    pub fatal_errors: usize,
    pub compiler_errors: usize,
    pub headers_not_found: std::collections::BTreeMap<String, usize>,
}

/// What a scip-clang run's `--show-compiler-diagnostics` output says.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CompilerDiagnostics {
    /// `fatal error:` markers and driver errors: each stops its TU (most
    /// often a header not found, or a target option the CPU refuses), and
    /// scip-clang still counts the TU as indexed.
    pub fatal_errors: usize,
    /// `error:` markers, the fatal ones included.
    pub compiler_errors: usize,
    /// Headers named by `fatal error: 'h' file not found`, by count.
    pub headers_not_found: std::collections::BTreeMap<String, usize>,
}

/// Reads scip-clang's diagnostics. Its workers write to one stderr, so a
/// line can be cut by another's; the markers are counted wherever they read
/// whole, and a header is named only where its whole message reads.
pub fn compiler_diagnostics(stderr: &str) -> CompilerDiagnostics {
    // A driver error (`error: option '-mmma' cannot be specified with
    // 'ppc64le'`, at the start of a line) stops its TU before parsing, as a
    // fatal error does, and scip-clang writes it an empty index.
    let driver_errors = stderr
        .lines()
        .filter(|line| line.starts_with("error: "))
        .count();
    let mut found = CompilerDiagnostics {
        fatal_errors: stderr.matches("fatal error: ").count() + driver_errors,
        compiler_errors: stderr.matches(" error: ").count() + driver_errors,
        ..Default::default()
    };
    for (at, _) in stderr.match_indices("fatal error: '") {
        let rest = &stderr[at + "fatal error: '".len()..];
        if let Some(end) = rest.find('\'') {
            let (header, tail) = rest.split_at(end);
            if tail.starts_with("' file not found") && !header.contains('\n') {
                *found
                    .headers_not_found
                    .entry(header.to_string())
                    .or_default() += 1;
            }
        }
    }
    found
}

/// Merges one language's rows from several configurations: one symbol per
/// (file, definition line, name) and one reference per (file, span, caller,
/// callee); the first configuration's row stands. A symbol another
/// configuration qualifies differently at the same address (scip-clang's
/// disambiguator hashes the signature, which a configuration's types can
/// change) is mapped to the standing qualified name in that configuration's
/// references, so a join on qualified names holds across configurations.
#[derive(Default)]
struct ConfigurationMerge {
    /// Per (file, definition line, name): each stored qualified name and the
    /// configuration (by order) that stored it. One configuration can hold
    /// several (a class's implicit constructors share its line); those stay
    /// distinct.
    symbols_at: HashMap<(String, i32, String), Vec<(String, usize)>>,
    /// Every qualified name a stored symbol row carries.
    stored: std::collections::HashSet<String>,
    /// The configuration (by order) that first wrote a row at each
    /// (file, span, caller, callee name).
    span_written_by: HashMap<(String, i32, i32, i32, i32, String, String), usize>,
    configurations_seen: usize,
    refs_at: std::collections::HashSet<(String, i32, i32, i32, i32, String, String, String)>,
    symbols: Vec<ScipSymbolRecord>,
    refs: Vec<ScipRefRecord>,
}

impl ConfigurationMerge {
    fn add(
        &mut self,
        configuration: &mut ConfigurationCoverage,
        symbols: Vec<ScipSymbolRecord>,
        refs: Vec<ScipRefRecord>,
    ) {
        let this = self.configurations_seen;
        self.configurations_seen += 1;
        let mut alias: HashMap<String, String> = HashMap::new();
        for symbol in symbols {
            let key = (
                symbol.file_path.clone(),
                symbol.line_start,
                symbol.name.clone(),
            );
            let standing = self.symbols_at.entry(key).or_default();
            if standing.iter().any(|(q, _)| *q == symbol.qualified_name) {
                // The same symbol again.
                configuration.symbols_collapsed += 1;
            } else if standing.len() == 1 && standing[0].1 != this {
                // The one symbol an earlier configuration stored here,
                // qualified differently in this one.
                alias.insert(symbol.qualified_name.clone(), standing[0].0.clone());
                configuration.symbols_collapsed += 1;
            } else {
                standing.push((symbol.qualified_name.clone(), this));
                self.stored.insert(symbol.qualified_name.clone());
                configuration.symbols_added += 1;
                self.symbols.push(symbol);
            }
        }
        type Span = (String, i32, i32, i32, i32, String, String);
        let mut span_callees: HashMap<Span, Vec<String>> = HashMap::new();
        for mut reference in refs {
            if let Some(standing) = alias.get(&reference.caller_qualified) {
                reference.caller_qualified = standing.clone();
            }
            if let Some(standing) = alias.get(&reference.callee_qualified) {
                reference.callee_qualified = standing.clone();
            }
            // A local with no definition in its document keeps the numbered
            // `local N` of its own index run; the configuration makes it
            // unique among the runs merged.
            if is_numbered_local(&reference.callee_qualified) {
                reference.callee_qualified =
                    format!("{} @{}", reference.callee_qualified, configuration.name);
            }
            // A dynamic row (an override a virtual call may run) stands
            // beside the direct row at its span, and beside the rows to the
            // other overrides, which share their name.
            //
            // One configuration can name several callees of one name at one
            // span: scip-clang writes a call inside a template whose overload
            // is not resolved there (`read(x)` in a template body) as a
            // reference to each overload. Each stands, numbered in the order
            // this configuration wrote them; another configuration's rows
            // collapse onto them by that number (its hashes can differ).
            let at_span = (
                reference.file_path.clone(),
                reference.line,
                reference.start_col,
                reference.end_line,
                reference.end_col,
                reference.caller_symbol.clone(),
                reference.callee_symbol.clone(),
            );
            // A callee a stored symbol row names (after the mapping above)
            // is told apart by that name: when one configuration's types
            // resolve a call to one overload and another's to a second
            // (`f(int64_t)` against `f(long)`), both are calls the source
            // makes, and each stands. A callee no stored row names (its
            // definition is outside the indexed files) is told apart only
            // by its order, so another configuration's differently hashed
            // copy collapses onto it.
            let distinct = if reference.ref_kind == "dynamic"
                || self.stored.contains(&reference.callee_qualified)
            {
                reference.callee_qualified.clone()
            } else {
                if self
                    .span_written_by
                    .get(&at_span)
                    .is_some_and(|first| *first != this)
                {
                    configuration.refs_collapsed += 1;
                    continue;
                }
                let named = span_callees.entry(at_span.clone()).or_default();
                let ordinal = match named.iter().position(|q| *q == reference.callee_qualified) {
                    Some(ordinal) => ordinal,
                    None => {
                        named.push(reference.callee_qualified.clone());
                        named.len() - 1
                    }
                };
                format!("#{ordinal}")
            };
            self.span_written_by.entry(at_span.clone()).or_insert(this);
            let key = (
                at_span.0, at_span.1, at_span.2, at_span.3, at_span.4, at_span.5, at_span.6,
                distinct,
            );
            if self.refs_at.insert(key) {
                configuration.refs_added += 1;
                self.refs.push(reference);
            } else {
                configuration.refs_collapsed += 1;
            }
        }
    }
}

/// The suffix of a SCIP symbol's last descriptor.
fn last_suffix(symbol: &str) -> Option<Suffix> {
    descriptors(symbol)?.last().map(|d| d.suffix)
}

/// scip-clang's scope for one file, `` `<file>/path`/ ``.
fn is_cxx_file_scope(symbol: &str) -> bool {
    descriptors(symbol).is_some_and(|descs| {
        descs.len() == 1
            && descs[0].suffix == Suffix::Namespace
            && descs[0].name.starts_with("<file>/")
    })
}

/// `symbol` placed in `path`'s file scope, in the SCIP grammar scip-clang
/// uses for its own file-scope names: `cxx . . $ foo(hash).` in `a.c` is
/// `` cxx . . $ `<file>/a.c`/foo(hash). ``. Its last descriptor, the one a
/// reader names or classifies by, is unchanged.
fn in_file_scope(symbol: &str, path: &str) -> String {
    let mut parts = symbol.splitn(5, ' ');
    let header: Vec<&str> = parts.by_ref().take(4).collect();
    match (header.as_slice(), parts.next()) {
        ([scheme, manager, package, version], Some(descriptors)) => format!(
            "{scheme} {manager} {package} {version} `<file>/{}`/{descriptors}",
            path.replace('`', "``")
        ),
        _ => symbol.to_string(),
    }
}

/// The file a scip-clang file-scope symbol names (`` `<file>/io.h`/ `` ->
/// `io.h`): at an `#include`, the file included.
fn cxx_file_scope_path(symbol: &str) -> Option<String> {
    if !is_cxx_file_scope(symbol) {
        return None;
    }
    descriptors(symbol)?
        .first()
        .and_then(|d| d.name.strip_prefix("<file>/").map(String::from))
}

/// Whether a scip-clang function or variable symbol is at namespace scope
/// (not a member of a type, whose `static` means something else).
fn at_namespace_scope(symbol: &str) -> bool {
    descriptors(symbol).is_some_and(|descs| match descs.as_slice() {
        [.., owner, last] => {
            matches!(last.suffix, Suffix::Method | Suffix::Term)
                && owner.suffix == Suffix::Namespace
        }
        [last] => matches!(last.suffix, Suffix::Method | Suffix::Term),
        [] => false,
    })
}

/// Whether the declaration whose name starts at `line`:`col` of `path` says
/// `static`: the word in the text before the name, from the end of the
/// previous statement or block on that line or the line before.
fn is_static_declaration(source: &mut SourceText, path: &str, line: i32, col: i32) -> bool {
    let (Ok(line), Ok(col)) = (usize::try_from(line), usize::try_from(col)) else {
        return false;
    };
    let before = source
        .line(path, line)
        .and_then(|text| text.get(..col))
        .unwrap_or("")
        .to_string();
    // The line before counts unless the declaration began on this line; a
    // comment or a preprocessor line there says nothing about it.
    let previous = line
        .checked_sub(1)
        .and_then(|l| source.line(path, l))
        .filter(|text| !before.contains(|c| matches!(c, ';' | '{' | '}')))
        .map(|text| text.split("//").next().unwrap_or(""))
        .filter(|text| !text.trim_start().starts_with('#'))
        .unwrap_or("")
        .to_string();
    let text = format!("{previous} {}", before.split("//").next().unwrap_or(""));
    let declaration = text
        .rsplit(|c| matches!(c, ';' | '{' | '}'))
        .next()
        .unwrap_or("");
    holds_word(declaration, "static")
}

/// The files `path` includes, directly or through the files they include.
fn visible_files<'a>(
    includes: &HashMap<String, Vec<String>>,
    memo: &'a mut HashMap<String, std::collections::HashSet<String>>,
    path: &str,
) -> &'a std::collections::HashSet<String> {
    if !memo.contains_key(path) {
        let mut seen: std::collections::HashSet<String> = Default::default();
        let mut pending: Vec<&str> = vec![path];
        while let Some(next) = pending.pop() {
            for included in includes.get(next).into_iter().flatten() {
                if seen.insert(included.clone()) {
                    pending.push(included);
                }
            }
        }
        memo.insert(path.to_string(), seen);
    }
    &memo[path]
}

/// The class a scip-clang constructor symbol belongs to
/// (`…$ impl#impl(d4f7…).` -> `…$ impl#`): a method named as the type
/// that owns it.
fn constructor_class(symbol: &str) -> Option<String> {
    let descs = descriptors(symbol)?;
    let [.., owner, method] = descs.as_slice() else {
        return None;
    };
    let plain = |name: &str| name.split('<').next().unwrap_or(name).to_string();
    if method.suffix != Suffix::Method
        || owner.suffix != Suffix::Type
        || plain(&method.name) != plain(&owner.name)
    {
        return None;
    }
    let paren = symbol.rfind('(')?;
    let hash = symbol[..paren].rfind('#')?;
    Some(symbol[..=hash].to_string())
}

/// Whether the source before a type's token ends a forwarding template's
/// argument list opening, `make_unique<` or `make_shared<` (the type's own
/// qualification, `ns::`, aside).
fn opens_forwarding_construction(before: &str) -> bool {
    let unqualified =
        before.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == ':');
    let opening = unqualified.trim_end();
    opening.ends_with("make_unique<") || opening.ends_with("make_shared<")
}

/// Every override of `method`, through overrides of overrides, each once.
fn overriders(overrides: &HashMap<String, Vec<String>>, method: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut pending = vec![method.to_string()];
    while let Some(next) = pending.pop() {
        for implementation in overrides.get(&next).into_iter().flatten() {
            if implementation != method && !found.contains(implementation) {
                found.push(implementation.clone());
                pending.push(implementation.clone());
            }
        }
    }
    found
}

/// `local N` exactly, as an index run numbers it.
fn is_numbered_local(qualified_name: &str) -> bool {
    qualified_name
        .strip_prefix("local ")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Tracked files under `run_dir` with one of `extensions`, from git.
fn tracked_files(run_dir: &Path, extensions: &[&str]) -> std::result::Result<Vec<String>, String> {
    let out = std::process::Command::new("git")
        .arg("ls-files")
        .arg("-z")
        .current_dir(run_dir)
        .output()
        .map_err(|e| format!("git ls-files: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git ls-files exited {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .split('\0')
        .filter(|path| {
            Path::new(path)
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| extensions.contains(&e))
        })
        .map(String::from)
        .collect())
}

/// The number of entries in a compilation database, or 0 if unreadable.
fn translation_units(compdb: &Path) -> usize {
    std::fs::read(compdb)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<serde_json::Value>>(&bytes).ok())
        .map_or(0, |entries| entries.len())
}

/// An exporter's argument list with its placeholders filled: `{output}`,
/// `{config}` and `{compdb}`.
fn exporter_args(
    exporter: &ScipExporterConfig,
    output: &str,
    config: &str,
    compdb: &str,
) -> Vec<String> {
    exporter
        .args
        .iter()
        .map(|a| {
            a.replace("{output}", output)
                .replace("{config}", config)
                .replace("{compdb}", compdb)
        })
        .collect()
}

/// Detect which exporters apply to a workspace and are available.
pub fn exporters_for_workspace(repo_root: &Path) -> Vec<&'static ScipExporterConfig> {
    let mut found = Vec::new();

    for exporter in all_exporters() {
        let has_files = exporter.extensions.iter().any(|ext| {
            glob::glob(&format!("{}/**/*.{}", repo_root.display(), ext))
                .map(|mut g| g.next().is_some())
                .unwrap_or(false)
        });

        if has_files {
            if which::which(exporter.command).is_ok() {
                found.push(exporter);
            } else {
                tracing::warn!(
                    command = exporter.command,
                    language = exporter.language_id,
                    "SCIP exporter not found in PATH — skipping {} call graph. {}",
                    exporter.language_id,
                    exporter.install_hint,
                );
            }
        }
    }

    found
}

// ─── Export summary ──────────────────────────────────────────

/// Result of running all applicable SCIP exporters.
#[derive(Debug, Default)]
pub struct ExportSummary {
    pub languages_exported: Vec<String>,
    pub languages_skipped: Vec<SkippedLanguage>,
    pub total_symbols: usize,
    pub total_refs: usize,
}

#[derive(Debug)]
pub struct SkippedLanguage {
    pub language: String,
    pub reason: String,
    pub install_hint: String,
}

/// Progress callback for the export process.
pub enum ScipProgress<'a> {
    Exporting {
        language: &'a str,
    },
    Ingested {
        language: &'a str,
        symbols: usize,
        refs: usize,
    },
    Skipped {
        language: &'a str,
        reason: &'a str,
    },
}

// ─── Export runner ───────────────────────────────────────────

/// Find the roots of all Cargo workspaces under `repo_root`.
///
/// A workspace root is any directory that contains a `Cargo.toml` with a
/// `[workspace]` section. We walk only one level deep to avoid false
/// positives inside `target/` or vendor directories.
///
/// **Single-repo case**: if `repo_root` itself has a `[workspace]` Cargo.toml,
/// it is returned immediately as the sole root.
///
/// **Monorepo case**: if `repo_root` contains no top-level `Cargo.toml`, the
/// function scans one level of subdirectories for workspace roots. This covers
/// repos whose workspace roots are siblings under a shared parent (e.g.
/// `corpus-engine/`, `sovereign/`, `cmnwlth/` under `commonwealth-ai/`).
/// To use this path from within a single-workspace sub-repo, pass the monorepo
/// parent explicitly — see `sovereign project init --workspace-root`.
pub fn find_cargo_workspace_roots(repo_root: &Path) -> Vec<std::path::PathBuf> {
    let mut roots = Vec::new();

    // Check repo_root itself first (single-workspace or root-level workspace).
    let root_cargo = repo_root.join("Cargo.toml");
    if root_cargo.exists() {
        if let Ok(s) = std::fs::read_to_string(&root_cargo) {
            if s.contains("[workspace]") {
                roots.push(repo_root.to_path_buf());
                return roots; // single-workspace repo — done
            }
        }
    }

    // No workspace at root — scan one level of subdirectories.
    if let Ok(entries) = std::fs::read_dir(repo_root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            // Skip common non-workspace directories.
            if matches!(name, "target" | ".git" | "node_modules" | ".sovereign") {
                continue;
            }
            let cargo_toml = path.join("Cargo.toml");
            if cargo_toml.exists() {
                if let Ok(s) = std::fs::read_to_string(&cargo_toml) {
                    if s.contains("[workspace]") {
                        roots.push(path);
                    }
                }
            }
        }
    }

    roots.sort(); // deterministic order
    roots
}

// ─── Exporter diagnostics ────────────────────────────────────

/// A language exporter that is needed for the workspace but not installed.
pub struct MissingExporter {
    pub language_id: &'static str,
    pub command: &'static str,
    pub install_hint: &'static str,
}

/// An exporter that is needed AND was resolved to a concrete binary.
///
/// Carries the absolute `path` rather than just the config so the spawn
/// in [`run_exporters_collect`] executes the very binary detection
/// found. Resolving by name at check time and again by name at spawn
/// time is how a daemon ends up reporting an exporter it cannot run:
/// the two lookups happen in different processes with different PATHs.
pub struct ResolvedExporter {
    pub config: &'static ScipExporterConfig,
    /// Absolute path to the exporter binary.
    pub path: std::path::PathBuf,
    /// Which probe found it — `ProcessPath` means a service daemon with
    /// a different environment may NOT see it.
    pub via: crate::tool_path::ResolvedVia,
}

/// Result of checking exporter availability across a set of workspace roots.
pub struct ExporterCheck {
    /// Exporters that are available, each resolved to an absolute path.
    pub available: Vec<ResolvedExporter>,
    /// Exporters that are needed (language files exist) but not installed.
    pub missing: Vec<MissingExporter>,
}

/// Check which SCIP exporters are available and which are missing across `roots`.
///
/// Unlike [`exporters_for_workspace`], this function surfaces *both* the
/// available exporters *and* those that are needed but absent — so callers can
/// show actionable install instructions instead of silently producing an empty
/// call graph.
///
/// Resolution goes through [`crate::tool_path::resolve`], NOT bare
/// `which`, and that is the whole point: `which` answers for whoever is
/// asking. The daemon runs under launchd/systemd with a minimal PATH
/// while `doctor` runs in the operator's shell, so a name-only lookup
/// let doctor report an exporter as present that the daemon could not
/// execute — the instrument validating the wrong environment
/// (ARCH §18.4). One resolver, same answer for both.
pub fn check_exporters(roots: &[std::path::PathBuf]) -> ExporterCheck {
    let mut available = Vec::new();
    let mut missing = Vec::new();

    for exporter in all_exporters() {
        let has_files = roots.iter().any(|root| {
            exporter.extensions.iter().any(|ext| {
                glob::glob(&format!("{}/**/*.{}", root.display(), ext))
                    .map(|mut g| g.next().is_some())
                    .unwrap_or(false)
            })
        });
        if !has_files {
            continue;
        }
        match crate::tool_path::resolve(exporter.command) {
            Some(found) => available.push(ResolvedExporter {
                config: exporter,
                path: found.path,
                via: found.via,
            }),
            None => missing.push(MissingExporter {
                language_id: exporter.language_id,
                command: exporter.command,
                install_hint: exporter.install_hint,
            }),
        }
    }

    ExporterCheck { available, missing }
}

/// Would a full SCIP export LEARN ANYTHING from this change set?
///
/// The export is a whole-workspace `rust-analyzer scip` pass that costs
/// ~11 GiB resident and several minutes. Until 2026-08-26 the daemon's
/// reindexer armed it purely on a cooldown, never asking WHAT had changed —
/// so editing a `.py`, `.sh`, `.json` or `.md` file scheduled a Rust export
/// that could not possibly produce a symbol the graph did not already have.
///
/// That is not merely wasteful on this host, it is dangerous: the export is
/// an 11 GiB tenant on a box whose measured memory wall is ~55 GiB, and on
/// 2026-08-26 one of them landed beside a 47 GiB judge daemon mid-flight.
/// Seven OOM kills that morning — each restart respawning this very export —
/// ended in a forced reboot.
///
/// Cheap by construction: no globbing. A file with that extension CHANGED,
/// which is proof that files with it exist — the existence glob
/// [`check_exporters`] runs is redundant here. Availability goes through
/// [`crate::tool_path::resolve`], the same resolver `check_exporters` uses,
/// because the daemon's PATH is not the operator's (§18.4) — and only for
/// exporters whose extensions actually changed.
///
/// Gates the FS-save path ONLY. Commit-triggered, startup and explicit
/// rebuilds stay ungated: a commit is the operator saying "done here".
///
/// Skipping is SAFE and never degrades the graph: an export that does not run
/// leaves the live graph exactly as it was, and the reindexer's tree-sitter
/// overlay keeps symbol definitions fresh on every save regardless. The thing
/// that lags a skipped export is precise cross-file edges — for a change set
/// containing no code the exporter covers, there are none to learn.
pub fn changed_extensions_have_exporter(
    changed_extensions: &std::collections::HashSet<String>,
) -> bool {
    exporters_covering(changed_extensions)
        .iter()
        .any(|exporter| crate::tool_path::resolve(exporter.command).is_some())
}

/// The exporters whose declared extensions intersect this change set.
///
/// Split out from [`changed_extensions_have_exporter`] so the mapping can be
/// tested without depending on which binaries happen to be installed on the
/// test machine — the availability half is environment, this half is policy.
pub fn exporters_covering(
    changed_extensions: &std::collections::HashSet<String>,
) -> Vec<&'static ScipExporterConfig> {
    if changed_extensions.is_empty() {
        return Vec::new();
    }
    all_exporters()
        .iter()
        .filter(|exporter| {
            exporter
                .extensions
                .iter()
                .any(|ext| changed_extensions.contains(*ext))
        })
        .collect()
}

/// Run all applicable SCIP exporters and ingest results into the graph.
///
/// For `workspace_level` exporters (e.g. rust-analyzer) the exporter is run
/// once per Cargo workspace root. In the single-repo case this is just the
/// repo root itself. In the monorepo case, pass the sibling workspace roots
/// explicitly via `workspace_roots` (discovered with
/// [`find_cargo_workspace_roots`] at `init` time and stored in `project.json`).
///
/// When `workspace_roots` is `None` the roots are auto-detected by calling
/// [`find_cargo_workspace_roots`] on `repo_root` — appropriate for single-repo
/// projects and as a fallback.
///
/// Returns a summary of what was exported and what was skipped.
pub async fn export_all(
    repo_root: &Path,
    output_dir: &Path,
    graph: &ScipGraph,
    workspace_roots: Option<&[std::path::PathBuf]>,
    // `+ Send + Sync` makes the reference safe to hold across
    // `await` boundaries in `tokio::spawn`'d tasks. The previous
    // signature was sound for CLI use, where the task is never
    // moved across threads, but broke the daemon's Reindexer.
    progress: &(dyn Fn(ScipProgress<'_>) + Send + Sync),
) -> Result<ExportSummary> {
    // Resolve the workspace roots to run exporters in.
    let owned_auto: Vec<std::path::PathBuf>;
    let resolved_roots: &[std::path::PathBuf] = match workspace_roots {
        Some(roots) => roots,
        None => {
            owned_auto = {
                let roots = find_cargo_workspace_roots(repo_root);
                if roots.is_empty() {
                    vec![repo_root.to_path_buf()]
                } else {
                    roots
                }
            };
            &owned_auto
        }
    };

    // Detect available exporters across all resolved roots.
    let exporters: Vec<ResolvedExporter> = {
        let check = check_exporters(resolved_roots);
        // Log missing exporters — callers are responsible for surfacing these
        // to users; this trace is a fallback for automated/non-interactive runs.
        for m in &check.missing {
            tracing::warn!(
                language = m.language_id,
                command = m.command,
                "SCIP exporter not found in PATH — {} call graph will be empty. {}",
                m.language_id,
                m.install_hint,
            );
        }
        check.available
    };

    let mut summary = ExportSummary::default();

    if exporters.is_empty() {
        tracing::warn!("No SCIP exporters available — call graph will be empty");
        return Ok(summary);
    }

    // Symbol count BEFORE we touch anything. The viability check at the end
    // uses it to refuse replacing a populated graph with an empty/degraded
    // export. We deliberately DO NOT clear up front any more: the old
    // `graph.clear()` here is exactly what wiped a good index when a
    // present-in-PATH-but-broken exporter (e.g. a stale rust-analyzer shim)
    // then failed at runtime, leaving the graph empty yet returning Ok.
    let prior_symbols = graph.symbol_count().await;

    // Run every available exporter and COLLECT all parsed rows (no graph
    // mutation yet) — shared with `export_changed` so the exporter plumbing
    // lives in exactly one place.
    let Collected {
        symbols: all_symbols,
        refs: all_refs,
        omissions,
        coverage,
    } = run_exporters_collect(
        &exporters,
        resolved_roots,
        output_dir,
        progress,
        &mut summary,
    )
    .await?;

    // ── Viability gate — the "never wipe on failure" contract ──
    // Only now, with the full export collected, do we decide whether it is safe
    // to replace the graph. A non-viable export (0 symbols after an exporter
    // failed, a populated graph collapsing to empty, or a >50% symbol loss
    // coinciding with a failure) is REFUSED: we return `ExportAborted` and
    // leave the existing graph untouched, rather than swapping in a wipe and
    // reporting success. Callers fail closed on this — the CLI prints an error
    // and the daemon Reindexer's `?` bails before its staging→live rename.
    let had_failures = !summary.languages_skipped.is_empty();
    if let Err(reason) = export_is_viable(all_symbols.len(), had_failures, prior_symbols) {
        tracing::error!(
            collected_symbols = all_symbols.len(),
            prior_symbols,
            had_failures,
            skipped = ?summary.languages_skipped.iter().map(|s| &s.language).collect::<Vec<_>>(),
            "SCIP export refused — existing graph preserved: {reason}"
        );
        return Err(Error::ExportAborted(reason));
    }

    // Atomically swap the freshly-collected export in. The graph is never
    // observably empty mid-swap, and a failure here rolls back to the prior
    // graph (see `ScipGraph::replace_all`).
    graph.replace_all(all_symbols, all_refs).await?;

    // Record the export in the graph.
    graph.record_export().await;
    graph
        .record_languages(
            &summary
                .languages_exported
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>(),
        )
        .await;
    graph.record_omissions(&omissions).await;
    graph.record_coverage(&coverage).await;

    Ok(summary)
}

/// Run every available exporter across the resolved workspace roots and
/// COLLECT all parsed (symbols, refs). Per-language failures are recorded
/// into `summary.languages_skipped` and the run continues — the caller
/// decides viability and how to apply the rows. Shared by `export_all`
/// (full atomic replace) and `export_changed` (per-file merge); neither
/// touches the graph here.
async fn run_exporters_collect(
    exporters: &[ResolvedExporter],
    resolved_roots: &[std::path::PathBuf],
    output_dir: &Path,
    progress: &(dyn Fn(ScipProgress<'_>) + Send + Sync),
    summary: &mut ExportSummary,
) -> Result<Collected> {
    // Collect every language's parsed rows first, then swap them in atomically
    // via `replace_all` — never clear-then-hope.
    let mut all_symbols: Vec<ScipSymbolRecord> = Vec::new();
    let mut all_refs: Vec<ScipRefRecord> = Vec::new();
    // Rows left out, by reason (past upstream, 2026-12-04): recorded in
    // `scip_meta` by `export_all`, so an absence is named, not silent.
    let mut omissions = Omissions::default();
    let mut coverage = Coverage::default();

    std::fs::create_dir_all(output_dir).map_err(Error::Io)?;

    for resolved in exporters {
        let exporter = resolved.config;
        // workspace_level exporters run once per Cargo workspace root so that
        // each workspace's own feature set is applied correctly.
        let run_dirs: &[std::path::PathBuf] = if exporter.workspace_level {
            resolved_roots
        } else {
            std::slice::from_ref(&resolved_roots[0]) // use first root as cwd
        };

        for run_dir in run_dirs {
            // Skip this workspace if it has no files for this language.
            let has_files = exporter.extensions.iter().any(|ext| {
                glob::glob(&format!("{}/**/*.{}", run_dir.display(), ext))
                    .map(|mut g| g.next().is_some())
                    .unwrap_or(false)
            });
            if !has_files {
                continue;
            }

            let ws_label = run_dir.file_name().and_then(|n| n.to_str()).unwrap_or("?");

            // An exporter that reads a compilation database (scip-clang) with
            // none under this run dir is skipped and says why (past upstream,
            // 2026-12-04): run without one it would index nothing, or guess.
            let compdbs = if exporter.args.iter().any(|a| a.contains("{compdb}")) {
                let compdbs = find_compdbs(run_dir);
                if compdbs.is_empty() {
                    let looked = format!("{} under {}", COMPDB_LOCATIONS, run_dir.display());
                    tracing::warn!(
                        language = exporter.language_id,
                        workspace = ws_label,
                        "SCIP export skipped — no compilation database: {looked}",
                    );
                    summary.languages_skipped.push(SkippedLanguage {
                        language: format!("{} ({})", exporter.language_id, ws_label),
                        reason: format!(
                            "{} needs a compilation database and there is none: {looked}",
                            exporter.command
                        ),
                        install_hint: exporter.install_hint.to_string(),
                    });
                    progress(ScipProgress::Skipped {
                        language: exporter.language_id,
                        reason: "no compilation database",
                    });
                    continue;
                }
                compdbs
            } else {
                Vec::new()
            };
            // A compilation database under a build directory (`build/`,
            // `build-vulkan/`) names that directory as a build's output: rows
            // in files under any of them are generated, not in the commit,
            // and are left out and counted (2026-12-04). A database at the
            // root names no such directory.
            let generated_prefixes: Vec<String> = compdbs
                .iter()
                .filter_map(|(_, compdb)| compdb.parent())
                .filter_map(|dir| dir.strip_prefix(run_dir).ok())
                .filter(|rel| !rel.as_os_str().is_empty())
                .map(|rel| format!("{}/", rel.display()))
                .collect();
            // One run per configuration; an exporter with no compilation
            // database runs once, as upstream's did.
            let runs: Vec<Option<(String, std::path::PathBuf)>> = if compdbs.is_empty() {
                vec![None]
            } else {
                compdbs.into_iter().map(Some).collect()
            };
            let merging = runs.iter().any(Option::is_some);
            let mut merge = ConfigurationMerge::default();
            let mut indexed_files: std::collections::BTreeSet<String> = Default::default();

            for run in runs {
                let compdb = run
                    .as_ref()
                    .and_then(|(_, p)| p.to_str())
                    .unwrap_or("")
                    .to_owned();
                let configuration_name = run.as_ref().map(|(name, _)| name.clone());

                progress(ScipProgress::Exporting {
                    language: exporter.language_id,
                });

                // Unique output path per (language, workspace) to avoid collisions
                // when the same exporter runs in multiple workspaces.
                let scip_path = output_dir.join(match &configuration_name {
                    Some(name) => format!("{}-{}-{}.scip", exporter.language_id, ws_label, name),
                    None => format!("{}-{}.scip", exporter.language_id, ws_label),
                });

                // Write a temp config file if the exporter needs one (e.g. rust-analyzer
                // uses a JSON config to enable all Cargo features so feature-gated modules
                // appear in the SCIP output).
                let config_file: Option<tempfile::NamedTempFile> =
                    if let Some(json) = exporter.config_json {
                        let mut f = tempfile::NamedTempFile::new().map_err(Error::Io)?;
                        std::io::Write::write_all(&mut f, json.as_bytes()).map_err(Error::Io)?;
                        Some(f)
                    } else {
                        None
                    };
                let config_path_str = config_file
                    .as_ref()
                    .map(|f| f.path().to_str().unwrap_or("").to_owned())
                    .unwrap_or_default();

                let args = exporter_args(
                    exporter,
                    scip_path.to_str().unwrap_or(""),
                    &config_path_str,
                    &compdb,
                );

                // Spawn the ABSOLUTE path detection resolved, and hand the
                // child an augmented PATH. Both halves are required, and the
                // second is the non-obvious one: resolving the binary alone
                // still fails under a minimal service PATH because the
                // exporters shell out to their own runtimes — rust-analyzer
                // invokes `cargo`, and scip-typescript is a
                // `#!/usr/bin/env node` script that dies without node on
                // PATH. Existing PATH entries keep priority, so an
                // operator's explicit environment always wins.
                let mut cmd = tokio::process::Command::new(&resolved.path);
                cmd.args(&args)
                    .current_dir(run_dir)
                    .env("PATH", crate::tool_path::augmented_path_env())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::piped());
                // A full export is an O(workspace) CPU burn for minutes. Run
                // it niced so it yields to whatever the operator (or the
                // daemon's inference slots) is doing mid-flow; on an idle box
                // nice+10 still gets every core.
                #[cfg(unix)]
                unsafe {
                    cmd.pre_exec(|| {
                        let _ = libc::nice(10);
                        Ok(())
                    });
                }
                let output = cmd.output().await.map_err(Error::Io)?;

                // Config file is deleted when `config_file` drops at end of loop iteration.
                let status = output.status;

                if !status.success() {
                    let stderr_tail = String::from_utf8_lossy(&output.stderr);
                    let stderr_last = stderr_tail
                        .lines()
                        .rev()
                        .take(5)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect::<Vec<_>>()
                        .join("\n");
                    tracing::warn!(
                        language = exporter.language_id,
                        workspace = ws_label,
                        stderr = %stderr_last,
                        "SCIP export failed — {} call graph unavailable for {}",
                        exporter.language_id, ws_label,
                    );
                    summary.languages_skipped.push(SkippedLanguage {
                        language: match &configuration_name {
                            Some(name) => {
                                format!("{} ({}, {})", exporter.language_id, ws_label, name)
                            }
                            None => format!("{} ({})", exporter.language_id, ws_label),
                        },
                        reason: format!(
                            "{} exited with status {}{}",
                            exporter.command,
                            status,
                            if stderr_last.is_empty() {
                                String::new()
                            } else {
                                format!("\n{stderr_last}")
                            }
                        ),
                        install_hint: exporter.install_hint.to_string(),
                    });
                    progress(ScipProgress::Skipped {
                        language: exporter.language_id,
                        reason: "export failed",
                    });
                    continue;
                }

                // Parse this language's SCIP file and COLLECT its rows. We do not
                // touch the graph here — the atomic replace happens once at the
                // end, only if the whole export proves viable.
                let ParsedIndex {
                    symbols: mut parsed_symbols,
                    refs: mut parsed_refs,
                    omissions: left_out,
                    documents,
                } = parse_scip_file_detailed_off_worker(scip_path.clone(), exporter.language_id)
                    .await?;
                omissions.merge(&left_out);
                let generated = |path: &str| {
                    generated_prefixes
                        .iter()
                        .any(|p| path.starts_with(p.as_str()))
                };
                if !generated_prefixes.is_empty() {
                    let (before_symbols, before_refs) = (parsed_symbols.len(), parsed_refs.len());
                    parsed_symbols.retain(|s| !generated(&s.file_path));
                    parsed_refs.retain(|r| !generated(&r.file_path));
                    omissions.symbols(Omission::Generated, before_symbols - parsed_symbols.len());
                    omissions.refs(Omission::Generated, before_refs - parsed_refs.len());
                }
                let sym_count = parsed_symbols.len();
                let ref_count = parsed_refs.len();

                match run.as_ref() {
                    Some((name, compdb_path)) => {
                        let files: std::collections::BTreeSet<String> =
                            documents.into_iter().filter(|d| !generated(d)).collect();
                        indexed_files.extend(files.iter().cloned());
                        let mut configuration = ConfigurationCoverage {
                            name: name.clone(),
                            language: exporter.language_id.to_string(),
                            compile_commands: compdb_path
                                .strip_prefix(run_dir)
                                .unwrap_or(compdb_path)
                                .display()
                                .to_string(),
                            translation_units: translation_units(compdb_path),
                            file_count: files.len(),
                            files,
                            ..Default::default()
                        };
                        if exporter.args.contains(&"--show-compiler-diagnostics") {
                            let found =
                                compiler_diagnostics(&String::from_utf8_lossy(&output.stderr));
                            configuration.fatal_errors = found.fatal_errors;
                            configuration.compiler_errors = found.compiler_errors;
                            configuration.headers_not_found = found.headers_not_found;
                        }
                        merge.add(&mut configuration, parsed_symbols, parsed_refs);
                        // The summary counts rows stored: what this
                        // configuration added, not what it held.
                        summary.total_symbols += configuration.symbols_added;
                        summary.total_refs += configuration.refs_added;
                        coverage.configurations.push(configuration);
                    }
                    None => {
                        all_symbols.extend(parsed_symbols);
                        all_refs.extend(parsed_refs);
                        summary.total_symbols += sym_count;
                        summary.total_refs += ref_count;
                    }
                }

                if !summary
                    .languages_exported
                    .contains(&exporter.language_id.to_string())
                {
                    summary
                        .languages_exported
                        .push(exporter.language_id.to_string());
                }

                progress(ScipProgress::Ingested {
                    language: exporter.language_id,
                    symbols: sym_count,
                    refs: ref_count,
                });

                // Clean up the SCIP file.
                let _ = std::fs::remove_file(&scip_path);
            }

            if merging {
                all_symbols.append(&mut merge.symbols);
                all_refs.append(&mut merge.refs);
                // The tracked files no configuration compiled, named so an
                // answer can say what it does not cover (rule 8).
                match tracked_files(run_dir, exporter.extensions) {
                    Ok(tracked) => {
                        let uncovered = coverage.uncovered.get_or_insert_with(Vec::new);
                        uncovered
                            .extend(tracked.into_iter().filter(|f| !indexed_files.contains(f)));
                    }
                    Err(error) => coverage.uncovered_error = Some(error),
                }
            }
        }
    }

    Ok(Collected {
        symbols: all_symbols,
        refs: all_refs,
        omissions,
        coverage,
    })
}

/// What [`run_exporters_collect`] gathered across every exporter.
struct Collected {
    symbols: Vec<ScipSymbolRecord>,
    refs: Vec<ScipRefRecord>,
    omissions: Omissions,
    coverage: Coverage,
}

/// Summary of an incremental changed-files re-index.
#[derive(Debug, Default)]
pub struct ChangedExportSummary {
    /// Files whose rows were re-indexed (deleted + re-inserted).
    pub files_merged: usize,
    pub symbols_merged: usize,
    pub refs_merged: usize,
    pub languages: Vec<String>,
    pub languages_skipped: Vec<SkippedLanguage>,
}

/// Incrementally re-index ONLY `changed_files` and merge the result into the
/// graph, leaving every OTHER file's symbols/refs untouched. Runs the same
/// exporters as `export_all`, keeps just the rows whose `file_path` EXACTLY
/// matches a changed file, and applies them via `ScipGraph::replace_files`
/// (which also drops the merged files from the stale set).
///
/// Correctness rests on one invariant the whole system already relies on: the
/// stored `file_path` (`doc.relative_path`), the stale-set entries
/// (`CodeWatcher` passes the workspace-relative path), and `changed_files`
/// here are all the SAME workspace-relative form — so exact matching on the
/// delete-set and the insert rows never drifts. Callers should pass the
/// relative paths from `ScipGraph::stale_files_snapshot()` (or git).
///
/// This NEVER wipes on failure: a failed exporter simply contributes no rows,
/// and unchanged files keep their entries. NOTE: whole-workspace exporters
/// (e.g. rust-analyzer) still run over the whole workspace, so the exporter
/// cost is unchanged for Rust — the win here is a scoped, safe DB merge and
/// staleness clearing, not a cheaper exporter run. True sub-second Rust
/// freshness wants a tree-sitter overlay feeding `replace_files` directly.
pub async fn export_changed(
    repo_root: &Path,
    output_dir: &Path,
    graph: &ScipGraph,
    changed_files: &[String],
    workspace_roots: Option<&[std::path::PathBuf]>,
    progress: &(dyn Fn(ScipProgress<'_>) + Send + Sync),
) -> Result<ChangedExportSummary> {
    let mut result = ChangedExportSummary::default();
    if changed_files.is_empty() {
        return Ok(result);
    }

    // Resolve roots (same policy as export_all).
    let owned_auto: Vec<std::path::PathBuf>;
    let resolved_roots: &[std::path::PathBuf] = match workspace_roots {
        Some(roots) => roots,
        None => {
            owned_auto = {
                let roots = find_cargo_workspace_roots(repo_root);
                if roots.is_empty() {
                    vec![repo_root.to_path_buf()]
                } else {
                    roots
                }
            };
            &owned_auto
        }
    };

    let exporters = check_exporters(resolved_roots).available;
    if exporters.is_empty() {
        return Ok(result);
    }
    std::fs::create_dir_all(output_dir).map_err(Error::Io)?;

    let mut summary = ExportSummary::default();
    // Left-out rows are recorded by full exports only; a changed-files merge
    // takes the same rows a full export would keep.
    let Collected {
        symbols: collected_syms,
        refs: collected_refs,
        ..
    } = run_exporters_collect(
        &exporters,
        resolved_roots,
        output_dir,
        progress,
        &mut summary,
    )
    .await?;

    // Keep only rows for the changed files (exact match on the shared
    // relative form — see the invariant above).
    let changed: std::collections::HashSet<&str> =
        changed_files.iter().map(|s| s.as_str()).collect();
    let syms: Vec<ScipSymbolRecord> = collected_syms
        .into_iter()
        .filter(|s| changed.contains(s.file_path.as_str()))
        .collect();
    let refs: Vec<ScipRefRecord> = collected_refs
        .into_iter()
        .filter(|r| changed.contains(r.file_path.as_str()))
        .collect();

    result.files_merged = changed_files.len();
    result.symbols_merged = syms.len();
    result.refs_merged = refs.len();
    result.languages = summary.languages_exported.clone();
    result.languages_skipped = summary.languages_skipped;

    // Merge only the changed files' rows; every other file stays put, and a
    // failed exporter cannot degrade them.
    graph.replace_files(changed_files, syms, refs).await?;

    Ok(result)
}

/// Decide whether a freshly-collected full export may replace the live graph,
/// or whether replacing it would destroy data (the P0 "refresh wiped the
/// index" class). Pure — no I/O — so the policy is unit-testable in isolation.
///
/// Returns `Err(reason)` when the caller must PRESERVE the existing graph:
///   (a) 0 symbols collected while an exporter failed — the canonical
///       broken-exporter wipe (protects the daemon's empty-staging→rename
///       path, where `prior_symbols` is 0 and only this rule fires);
///   (b) a previously-populated graph collapsing to 0 symbols, even with no
///       reported failure — zero-from-nonzero on a full export is a wipe
///       signature (protects the CLI live-graph path);
///   (c) a >50% symbol loss that coincides with an exporter failure — far more
///       likely a partial/broken export than a real mass deletion.
/// Otherwise `Ok(())` — including legitimate first builds (prior 0, no failure)
/// and normal edits.
fn export_is_viable(
    collected_symbols: usize,
    had_failures: bool,
    prior_symbols: usize,
) -> std::result::Result<(), String> {
    if collected_symbols == 0 && had_failures {
        return Err(format!(
            "export produced 0 symbols and one or more exporters failed at runtime; \
             preserving existing graph ({prior_symbols} symbols)"
        ));
    }
    if collected_symbols == 0 && prior_symbols > 0 {
        return Err(format!(
            "export produced 0 symbols but the graph currently holds {prior_symbols}; \
             a full export collapsing to empty is a wipe — preserving existing graph"
        ));
    }
    if had_failures && prior_symbols > 0 && collected_symbols.saturating_mul(2) < prior_symbols {
        return Err(format!(
            "export produced {collected_symbols} symbols, under half the existing \
             {prior_symbols}, while an exporter failed; likely a degraded export — \
             preserving existing graph"
        ));
    }
    Ok(())
}

// ─── SCIP file parsing ──────────────────────────────────────

/// [`parse_scip_file`] on the blocking pool: decoding a large index is seconds
/// of CPU, and inline in the rebuild it held the runtime's driver
/// ([`crate::off_worker`]).
// Since 2026-12-04 the export calls the counted form below; upstream's
// off_worker test still drives this one.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) async fn parse_scip_file_off_worker(
    path: std::path::PathBuf,
    language_id: &'static str,
) -> Result<(Vec<ScipSymbolRecord>, Vec<ScipRefRecord>)> {
    crate::off_worker::run("parse_scip_file", move || {
        parse_scip_file(&path, language_id)
    })
    .await
    .map_err(Error::Database)?
}

/// Parse a SCIP protobuf file and extract symbols + references.
///
/// The SCIP format encodes an `Index` containing `Document`s, each with
/// `Occurrence`s and `SymbolInformation`. We build caller/callee
/// relationships by tracking which function scope each occurrence falls
/// within.
pub fn parse_scip_file(
    path: &Path,
    language_id: &str,
) -> Result<(Vec<ScipSymbolRecord>, Vec<ScipRefRecord>)> {
    parse_scip_file_counted(path, language_id).map(|(symbols, refs, _)| (symbols, refs))
}

/// [`parse_scip_file`], also returning the rows it left out and why.
///
/// Past upstream (corpus-engine-core, 2026-12-04): the `cpp` exporter's
/// symbols (scip-clang) are named by [`crate::cxx_names`], which reads the
/// SCIP grammar; every other exporter's global symbols are named exactly as
/// upstream names them. For every exporter, a local is named by its source
/// token ([`SourceText`]), and a symbol with no definition occurrence in its
/// document is left out and counted instead of stored at (0, 0).
pub fn parse_scip_file_counted(
    path: &Path,
    language_id: &str,
) -> Result<(Vec<ScipSymbolRecord>, Vec<ScipRefRecord>, Omissions)> {
    parse_scip_file_detailed(path, language_id)
        .map(|parsed| (parsed.symbols, parsed.refs, parsed.omissions))
}

/// One index read: its rows, the rows left out, and the documents it holds
/// (the files that configuration compiled, headers included).
#[derive(Debug, Default)]
pub struct ParsedIndex {
    pub symbols: Vec<ScipSymbolRecord>,
    pub refs: Vec<ScipRefRecord>,
    pub omissions: Omissions,
    pub documents: Vec<String>,
}

/// [`parse_scip_file_detailed`] on the blocking pool.
pub(crate) async fn parse_scip_file_detailed_off_worker(
    path: std::path::PathBuf,
    language_id: &'static str,
) -> Result<ParsedIndex> {
    crate::off_worker::run("parse_scip_file", move || {
        parse_scip_file_detailed(&path, language_id)
    })
    .await
    .map_err(Error::Database)?
}

/// [`parse_scip_file_counted`], also naming the index's documents.
pub fn parse_scip_file_detailed(path: &Path, language_id: &str) -> Result<ParsedIndex> {
    let data = std::fs::read(path).map_err(Error::Io)?;

    let index = scip_proto::Index::decode(&*data)
        .map_err(|e| Error::Database(format!("SCIP decode: {e}")))?;
    let documents: Vec<String> = index
        .documents
        .iter()
        .map(|doc| doc.relative_path.clone())
        .collect();

    let mut symbols = Vec::new();
    let mut refs = Vec::new();
    let mut omissions = Omissions::default();
    let project_root = index
        .metadata
        .as_ref()
        .map(|m| m.project_root.as_str())
        .unwrap_or("");
    let mut cxx = (language_id == CPP_LANGUAGE).then(|| CxxNamer::new(project_root));
    let mut source = SourceText::new(project_root);
    // scip-clang: each class's constructors written in the source (not the
    // implicit ones it defines at the class's name), and where each is
    // declared, for its parameter count.
    let mut constructors: HashMap<String, Vec<String>> = HashMap::new();
    let mut constructor_sites: HashMap<String, (String, usize, usize, bool)> = HashMap::new();
    if cxx.is_some() {
        let mut implicit: std::collections::HashSet<String> = Default::default();
        for doc in &index.documents {
            let defines = |occ: &scip_proto::Occurrence| {
                (occ.symbol_roles & scip_proto::SymbolRole::DEFINITION) != 0
            };
            let type_positions: std::collections::HashSet<(i32, i32)> = doc
                .occurrences
                .iter()
                .filter(|occ| defines(occ) && last_suffix(&occ.symbol) == Some(Suffix::Type))
                .map(|occ| {
                    (
                        occ.range.first().copied().unwrap_or(-1),
                        occ.range.get(1).copied().unwrap_or(-1),
                    )
                })
                .collect();
            for occ in &doc.occurrences {
                let Some(class) = constructor_class(&occ.symbol) else {
                    continue;
                };
                let position = (
                    occ.range.first().copied().unwrap_or(-1),
                    occ.range.get(1).copied().unwrap_or(-1),
                );
                if defines(occ) && type_positions.contains(&position) {
                    implicit.insert(occ.symbol.clone());
                    continue;
                }
                let listed = constructors.entry(class).or_default();
                if !listed.contains(&occ.symbol) {
                    listed.push(occ.symbol.clone());
                }
                if let Some((_, _, line, end)) = scip_proto::range_span(&occ.range) {
                    let (Ok(line), Ok(end)) = (usize::try_from(line), usize::try_from(end)) else {
                        continue;
                    };
                    let site = (doc.relative_path.clone(), line, end, defines(occ));
                    match constructor_sites.get(&occ.symbol) {
                        Some((_, _, _, true)) => {}
                        Some(_) if !site.3 => {}
                        _ => {
                            constructor_sites.insert(occ.symbol.clone(), site);
                        }
                    }
                }
            }
        }
        for listed in constructors.values_mut() {
            listed.retain(|c| !implicit.contains(c));
        }
    }
    // scip-clang: internal linkage. scip-clang names a `static` function or
    // variable at namespace scope as it names an external one (`foo(hash).`),
    // so two files' distinct `static foo` share one symbol, and a reference
    // to either names both. A reference can reach only the internal
    // definition its own translation unit holds: one in its own file or in a
    // header that file includes. So an internal definition is qualified by
    // its file (`` `<file>/path`/foo(hash). ``, scip-clang's own form for a file-scope name), and a reference to the symbol names the
    // one definition its file can see; with none visible it names the
    // external definition when there is one, else the only internal one,
    // else it stays unqualified and is counted.
    let mut internal_defs: HashMap<String, Vec<String>> = HashMap::new();
    let mut external_defs: std::collections::HashSet<String> = Default::default();
    let mut includes: HashMap<String, Vec<String>> = HashMap::new();
    if cxx.is_some() {
        for doc in &index.documents {
            for occ in &doc.occurrences {
                let defines = (occ.symbol_roles & scip_proto::SymbolRole::DEFINITION) != 0;
                if !defines {
                    if let Some(included) = cxx_file_scope_path(&occ.symbol) {
                        let listed = includes.entry(doc.relative_path.clone()).or_default();
                        if !listed.contains(&included) {
                            listed.push(included);
                        }
                    }
                    continue;
                }
                // A symbol scip-clang already places in a file scope
                // (`` `<file>/a.c`/x. ``) is that file's alone.
                if occ.symbol.starts_with("local ")
                    || !at_namespace_scope(&occ.symbol)
                    || occ.symbol.contains(" `<file>/")
                {
                    continue;
                }
                let (Some(&line), Some(&col)) = (occ.range.first(), occ.range.get(1)) else {
                    continue;
                };
                if is_static_declaration(&mut source, &doc.relative_path, line, col) {
                    let listed = internal_defs.entry(occ.symbol.clone()).or_default();
                    if !listed.contains(&doc.relative_path) {
                        listed.push(doc.relative_path.clone());
                    }
                } else {
                    external_defs.insert(occ.symbol.clone());
                }
            }
        }
    }
    let mut visible_from: HashMap<String, std::collections::HashSet<String>> = HashMap::new();
    // scip-clang: each virtual method's overrides, from the overrides'
    // `is_implementation` relationships anywhere in the index.
    let mut overrides: HashMap<String, Vec<String>> = HashMap::new();
    if cxx.is_some() {
        for info in index
            .documents
            .iter()
            .flat_map(|doc| doc.symbols.iter())
            .chain(index.external_symbols.iter())
        {
            for relationship in info.relationships.iter().filter(|r| r.is_implementation) {
                let implementation = scip_proto::sym_to_string(&info.symbol);
                let listed = overrides.entry(relationship.symbol.clone()).or_default();
                if !listed.contains(&implementation) {
                    listed.push(implementation);
                }
            }
        }
    }

    for doc in &index.documents {
        let file_path = &doc.relative_path;
        let language = if doc.language.is_empty() {
            language_id.to_string()
        } else {
            doc.language.clone()
        };

        // Past upstream (2026-12-04), every indexer: a local's name is its
        // token at its first definition in this document (`local N` is unique
        // only within the document and names nothing a reader can check).
        // `None`: defined here, but its token could not be read.
        //
        // A local declared inside a macro's expansion has its definition at
        // the macro's name (scip-clang places it there: llama.cpp's
        // LLAMA_LOAD_LOCALS declares `n_embd` and its kin), so that token is
        // the macro's, not the local's. Such a local is named by its token at
        // its first reference that is not itself at a macro.
        let at = |occ: &scip_proto::Occurrence| {
            (
                occ.range.first().copied().unwrap_or(-1),
                occ.range.get(1).copied().unwrap_or(-1),
            )
        };
        let macro_positions: std::collections::HashSet<(i32, i32)> = doc
            .occurrences
            .iter()
            .filter(|occ| !occ.symbol.starts_with("local ") && occ.symbol.ends_with('!'))
            .map(at)
            .collect();
        let mut local_names: HashMap<&str, Option<String>> = HashMap::new();
        // scip-clang: where each local is defined. Its `local N` is numbered
        // per index run, so the same variable has another N in another
        // configuration and the same N names another variable there; a
        // reference's callee is qualified by the definition position and
        // name instead (`local 37:4 n_embd`), the same in every
        // configuration.
        let mut local_positions: HashMap<&str, (i32, i32)> = HashMap::new();
        for occ in &doc.occurrences {
            if (occ.symbol_roles & scip_proto::SymbolRole::DEFINITION) != 0
                && occ.symbol.starts_with("local ")
                && !local_names.contains_key(occ.symbol.as_str())
            {
                let name = if macro_positions.contains(&at(occ)) {
                    doc.occurrences
                        .iter()
                        .filter(|use_| {
                            use_.symbol == occ.symbol
                                && (use_.symbol_roles & scip_proto::SymbolRole::DEFINITION) == 0
                                && !macro_positions.contains(&at(use_))
                        })
                        .find_map(|use_| source.token_at(file_path, &use_.range))
                } else {
                    source.token_at(file_path, &occ.range)
                };
                local_names.insert(occ.symbol.as_str(), name);
                local_positions.insert(occ.symbol.as_str(), at(occ));
            }
        }

        // scip-clang: each definition's last line, read from the source
        // (`SourceText::extent`), since scip-clang 0.4.3 writes no
        // `enclosing_range`. Upstream guessed 50 lines past the name for a
        // definition without one: a reference deeper than that in a longer
        // function had no caller, and one in the 50 lines after a short
        // definition (a field, a parameter, an implicit destructor at its
        // class's name) was given that definition as its caller.
        //
        // Left without an extent: a definition at a macro's name (the
        // macro's expansion wrote it; its body is not at that name in the
        // source), and a function at the same position as a type (an
        // implicit constructor, destructor or operator, which scip-clang
        // places at its class's name and which has no body in the source).
        // By position and symbol: an implicit member shares its class's
        // position, not its extent.
        let mut derived_end: HashMap<((i32, i32), &str), i32> = HashMap::new();
        if cxx.is_some() {
            let type_positions: std::collections::HashSet<(i32, i32)> = doc
                .occurrences
                .iter()
                .filter(|occ| {
                    (occ.symbol_roles & scip_proto::SymbolRole::DEFINITION) != 0
                        && last_suffix(&occ.symbol) == Some(Suffix::Type)
                })
                .map(at)
                .collect();
            for occ in &doc.occurrences {
                if (occ.symbol_roles & scip_proto::SymbolRole::DEFINITION) == 0
                    || occ.symbol.starts_with("local ")
                    || !occ.enclosing_range.is_empty()
                {
                    continue;
                }
                let kind = match last_suffix(&occ.symbol) {
                    Some(Suffix::Method) => Extent::Callable,
                    Some(Suffix::Type) => Extent::Type,
                    Some(Suffix::Namespace) => Extent::Namespace,
                    Some(Suffix::Term) => Extent::Term,
                    Some(Suffix::Macro) => Extent::Macro,
                    _ => continue,
                };
                if kind != Extent::Macro && macro_positions.contains(&at(occ)) {
                    continue;
                }
                if kind == Extent::Callable && type_positions.contains(&at(occ)) {
                    continue;
                }
                let Some((_, _, name_line, name_end)) = scip_proto::range_span(&occ.range) else {
                    continue;
                };
                let (Ok(line), Ok(col)) = (usize::try_from(name_line), usize::try_from(name_end))
                else {
                    continue;
                };
                if let Some(end) = source.extent(file_path, line, col, kind) {
                    derived_end.insert(
                        (at(occ), occ.symbol.as_str()),
                        i32::try_from(end).unwrap_or(i32::MAX),
                    );
                }
            }
        }

        // Collect symbol definitions from SymbolInformation entries.
        // Note: sym_info.symbol is Vec<u8> (not String) because
        // rust-analyzer sometimes emits non-UTF-8 SCIP symbols. We
        // convert to String with lossy replacement at comparison sites.
        for sym_info in &doc.symbols {
            if sym_info.symbol.is_empty() {
                continue;
            }
            let sym_str = scip_proto::sym_to_string(&sym_info.symbol);
            let display_name = if sym_str.starts_with("local ") {
                // Every indexer: a local is named by its definition token.
                match local_names.get(sym_str.as_str()) {
                    Some(Some(name)) => name.clone(),
                    Some(None) => {
                        omissions.symbols(Omission::LocalWithoutName, 1);
                        continue;
                    }
                    None => {
                        omissions.symbols(Omission::NoDefinitionInRepo, 1);
                        continue;
                    }
                }
            } else {
                match cxx.as_mut().map(|namer| namer.name(&sym_str)) {
                    Some(CxxName::Name(name) | CxxName::Local(name)) => name,
                    Some(CxxName::Omit(why)) => {
                        omissions.symbols(why, 1);
                        continue;
                    }
                    None => match scip_python_module_name(&sym_str) {
                        Some(module) => module,
                        None if sym_info.display_name.is_empty() => {
                            scip_proto::extract_symbol_name(&sym_str)
                        }
                        None => sym_info.display_name.clone(),
                    },
                }
            };

            // Find the definition occurrence to get line numbers. The BODY span
            // comes from `enclosing_range` (the whole function / type), NOT
            // `range` (just the name identifier). A single-line `range` is
            // `[line, start_col, END_COL]` — reading `range[2]` as a line was the
            // bug that stored an end-COLUMN as `line_end` for every definition,
            // making bodies un-extractable downstream (code-intel enrichment,
            // `symbol_lookup::read_symbol_body`). `enclosing_range` is
            // `[start_line, start_col, end_line, end_col]`; `[2]` is the true end
            // line. Mirrors the caller-scope logic below. Falls back to the name
            // range only for single-line symbols with no enclosing range
            // (const / field / variable).
            //
            // Past upstream (2026-12-04), every indexer: a symbol with no
            // definition occurrence in this document is no row. Upstream
            // stored it at (0, 0), an address that looks real and is not;
            // it is counted instead, and references to it keep their rows.
            let Some((line_start, line_end)) = doc
                .occurrences
                .iter()
                .find(|occ| {
                    occ.symbol == sym_str
                        && (occ.symbol_roles & scip_proto::SymbolRole::DEFINITION) != 0
                })
                .map(|occ| {
                    let start = occ.range.first().copied().unwrap_or(0);
                    // `range_lines` owns the 3-vs-4-element discrimination —
                    // see its doc comment. `.max(start)` is the invariant, not
                    // a patch: a span is never inverted, so a consumer can
                    // slice `line_start..=line_end` without a clamp of its own.
                    let end = scip_proto::range_lines(&occ.enclosing_range)
                        .map(|(_, e)| e)
                        .or_else(|| derived_end.get(&(at(occ), occ.symbol.as_str())).copied())
                        .or_else(|| scip_proto::range_lines(&occ.range).map(|(_, e)| e))
                        .unwrap_or(start)
                        .max(start);
                    (start, end)
                })
            else {
                omissions.symbols(Omission::NoDefinitionInRepo, 1);
                continue;
            };

            // scip-python defines a module at (0, 0). The row keeps that
            // address only when the module's name is written on that line;
            // otherwise the address names nothing and the row is counted.
            if scip_python_module_name(&sym_str).is_some()
                && !source
                    .line(file_path, usize::try_from(line_start).unwrap_or(usize::MAX))
                    .is_some_and(|text| holds_word(text, &display_name))
            {
                omissions.symbols(Omission::ModuleNameNotAtDefinition, 1);
                continue;
            }

            symbols.push(ScipSymbolRecord {
                name: display_name,
                qualified_name: if internal_defs
                    .get(&sym_str)
                    .is_some_and(|files| files.contains(file_path))
                {
                    in_file_scope(&sym_str, file_path)
                } else {
                    sym_str.clone()
                },
                kind: scip_proto::kind_to_str(sym_info.kind).to_string(),
                file_path: file_path.clone(),
                line_start,
                line_end,
                language: language.clone(),
            });
        }

        // Build caller/callee references.
        // Strategy: For each non-definition occurrence, determine which
        // enclosing definition scope it falls within. That scope is the
        // "caller", and the occurrence's symbol is the "callee".
        //
        // Each scope carries BOTH the bare display name (for human-
        // readable `caller_symbol` output) and the full SCIP descriptor
        // (for unambiguous cross-crate `caller_qualified`).
        // (qualified_caller, (start line, start column), end line, display_caller)
        let mut def_scopes: Vec<(String, (i32, i32), i32, String)> = Vec::new();
        // scip-clang only: the line spans of the scopes left out as callers,
        // so a reference only they enclose is counted apart from one at file
        // scope.
        let mut left_out_scopes: Vec<(i32, i32)> = Vec::new();
        for occ in &doc.occurrences {
            // Skip rust-analyzer `local N` symbols (local vars / block scopes). A
            // call's caller is the enclosing FUNCTION, never a local scope. Without
            // this, a short function whose body reads as a local scope makes the
            // local the innermost enclosing definition → the caller resolves to
            // `local 0`, whose package can't be parsed → every call edge drops as
            // "external" (we saw 0 capabilities on a fresh repo). Filtering locals
            // here lets the enclosing function win the scope race.
            if (occ.symbol_roles & scip_proto::SymbolRole::DEFINITION) != 0
                && !occ.symbol.starts_with("local ")
            {
                let start = occ.range.first().copied().unwrap_or(0);
                // Same decoder as the symbol span above. This one is not
                // cosmetic: the scope end decides which definition a reference
                // is attributed to, so a column read as a line silently
                // mis-assigns callers.
                //
                // Past upstream (2026-12-04), every indexer: a definition
                // whose extent is neither in the index nor read from the
                // source (scip-clang, above) is no scope. Upstream guessed
                // `start + 50`, so a parameter (`(self)` in scip-python) or a
                // field became the caller of everything in the 50 lines
                // after it, and a longer function lost its later references.
                // A file (scip-clang's `<file>/…/`) and a module
                // (scip-python's `…/__init__:`, defined at (0, 0)) enclose
                // their whole document; any other definition encloses more
                // closely, so it wins.
                let whole_document = scip_python_module_name(&occ.symbol).is_some()
                    || (cxx.is_some() && is_cxx_file_scope(&occ.symbol));
                let end = if whole_document {
                    i32::MAX
                } else {
                    match scip_proto::range_lines(&occ.enclosing_range)
                        .map(|(_, e)| e)
                        .or_else(|| derived_end.get(&(at(occ), occ.symbol.as_str())).copied())
                    {
                        Some(end) => end.max(start),
                        None => continue,
                    }
                };
                let start = (start, occ.range.get(1).copied().unwrap_or(0));
                // scip-clang: a scope it synthesized (an anonymous namespace
                // or type, a lambda) is no caller, as a local is none above;
                // the enclosing named definition wins. A file is named by its
                // path, as a scip-python module is by its own.
                let display = match cxx.as_mut().map(|namer| namer.name(&occ.symbol)) {
                    Some(CxxName::Name(name) | CxxName::Local(name)) => name,
                    Some(CxxName::Omit(_)) if whole_document => file_path.clone(),
                    Some(CxxName::Omit(_)) => {
                        left_out_scopes.push((start.0, end));
                        continue;
                    }
                    None if scip_python_module_name(&occ.symbol).is_some() => {
                        scip_python_module_name(&occ.symbol).unwrap_or_default()
                    }
                    None => doc
                        .symbols
                        .iter()
                        .find(|s| scip_proto::sym_to_string(&s.symbol) == occ.symbol)
                        .map(|s| {
                            if s.display_name.is_empty() {
                                scip_proto::extract_symbol_name(&scip_proto::sym_to_string(
                                    &s.symbol,
                                ))
                            } else {
                                s.display_name.clone()
                            }
                        })
                        .unwrap_or_else(|| scip_proto::extract_symbol_name(&occ.symbol)),
                };
                let qualified = if internal_defs
                    .get(&occ.symbol)
                    .is_some_and(|files| files.contains(file_path))
                {
                    in_file_scope(&occ.symbol, file_path)
                } else {
                    occ.symbol.clone()
                };
                def_scopes.push((qualified, start, end, display));
            }
        }

        // Sorted by where each begins: of the scopes holding a line, the
        // last to begin is the innermost.
        def_scopes.sort_by_key(|(_, start, _, _)| *start);

        // scip-clang: the methods of one name it wrote at one range. More
        // than one means it did not resolve the call there (a call inside
        // a template whose overload depends on a template parameter) and
        // wrote every overload in scope; each of those rows is a candidate
        // (`ref_kind = "candidate"`), not a direct reference. The rule a
        // reader applies: the references to one overload are its direct
        // rows, and its candidate rows are calls that may reach it.
        let mut overload_sets: HashMap<(Vec<i32>, String), std::collections::HashSet<&str>> =
            HashMap::new();
        if cxx.is_some() {
            for occ in &doc.occurrences {
                if (occ.symbol_roles & scip_proto::SymbolRole::DEFINITION) != 0 {
                    continue;
                }
                let Some(name) = descriptors(&occ.symbol)
                    .and_then(|d| d.last().cloned())
                    .filter(|d| d.suffix == Suffix::Method)
                    .map(|d| d.name)
                else {
                    continue;
                };
                overload_sets
                    .entry((occ.range.clone(), name))
                    .or_default()
                    .insert(occ.symbol.as_str());
            }
        }

        for occ in &doc.occurrences {
            // Skip definitions — they're not "calls".
            if (occ.symbol_roles & scip_proto::SymbolRole::DEFINITION) != 0 {
                continue;
            }
            if occ.symbol.is_empty() {
                continue;
            }

            let occ_line = occ.range.first().copied().unwrap_or(0);
            // Precise character span of the identifier token. rust-analyzer has
            // always emitted it; until 2026-08-20 the ingest decoded the line
            // and discarded the columns, which is why every reference in the
            // graph was a line pointer rather than a rewritable anchor. A range
            // we cannot decode records -1 (see `ScipRefRecord::has_span`) — a
            // defaulted 0 would point a rewriter at the head of the line.
            let (occ_start_col, occ_end_line, occ_end_col) =
                match scip_proto::range_span(&occ.range) {
                    Some((_, sc, el, ec)) => (sc, el, ec),
                    None => (-1, -1, -1),
                };

            // Find the enclosing definition scope (caller).
            let caller = def_scopes
                .iter()
                .rev()
                .find(|(_, start, end, _)| occ_line >= start.0 && occ_line <= *end);

            if let Some((caller_qualified, _, _, caller_name)) = caller {
                // A local: spelled as its symbol row spells it (every
                // indexer). One with no readable definition here (scip-python
                // lists imported names as locals with no definition
                // occurrence) is spelled by its token at this reference.
                let local = if occ.symbol.starts_with("local ") {
                    match local_names.get(occ.symbol.as_str()) {
                        Some(Some(name)) => Some(CxxName::Name(name.clone())),
                        // At a macro, the token there is the macro's.
                        Some(None) | None => Some(
                            match (!macro_positions.contains(&at(occ)))
                                .then(|| source.token_at(file_path, &occ.range))
                                .flatten()
                            {
                                Some(name) => CxxName::Name(name),
                                None => CxxName::Omit(Omission::LocalWithoutName),
                            },
                        ),
                    }
                } else {
                    None
                };
                let callee_name = match local.or_else(|| {
                    cxx.as_mut()
                        .map(|namer| namer.name_reference(&occ.symbol, file_path, &occ.range))
                }) {
                    Some(CxxName::Name(name) | CxxName::Local(name)) => Some(name),
                    Some(CxxName::Omit(why)) => {
                        omissions.refs(why, 1);
                        continue;
                    }
                    None => scip_python_module_name(&occ.symbol),
                };
                let callee_name = callee_name.unwrap_or_else(|| {
                    doc.symbols
                        .iter()
                        .find(|s| scip_proto::sym_to_string(&s.symbol) == occ.symbol)
                        .map(|s| {
                            if s.display_name.is_empty() {
                                scip_proto::extract_symbol_name(&scip_proto::sym_to_string(
                                    &s.symbol,
                                ))
                            } else {
                                s.display_name.clone()
                            }
                        })
                        .or_else(|| {
                            index
                                .external_symbols
                                .iter()
                                .find(|s| scip_proto::sym_to_string(&s.symbol) == occ.symbol)
                                .map(|s| {
                                    if s.display_name.is_empty() {
                                        scip_proto::extract_symbol_name(&scip_proto::sym_to_string(
                                            &s.symbol,
                                        ))
                                    } else {
                                        s.display_name.clone()
                                    }
                                })
                        })
                        .unwrap_or_else(|| scip_proto::extract_symbol_name(&occ.symbol))
                });

                // scip-python: a function, term or type is spelled by its
                // name wherever it is referenced. When the source at this
                // range spells another name and no `as` alias in the file
                // explains it, scip-python wrote the wrong symbol here (see
                // Omission::ScipPythonWrongSymbol); the row would be false.
                if is_scip_python_named_global(&occ.symbol) {
                    if let Some(token) = source.token_at(file_path, &occ.range) {
                        if token != callee_name
                            && !source.file_holds_word(file_path, &format!("as {token}"))
                        {
                            omissions.refs(Omission::ScipPythonWrongSymbol, 1);
                            continue;
                        }
                    }
                }

                let callee_qualified = match local_positions.get(occ.symbol.as_str()) {
                    Some((line, col)) if cxx.is_some() => {
                        format!("local {line}:{col} {callee_name}")
                    }
                    _ => match internal_defs.get(&occ.symbol) {
                        None => occ.symbol.clone(),
                        Some(files) => {
                            let visible = visible_files(&includes, &mut visible_from, file_path);
                            let reachable: Vec<&String> = files
                                .iter()
                                .filter(|f| *f == file_path || visible.contains(*f))
                                .collect();
                            match reachable.as_slice() {
                                [one] => in_file_scope(&occ.symbol, one),
                                [] if external_defs.contains(&occ.symbol) => occ.symbol.clone(),
                                [] if files.len() == 1 => in_file_scope(&occ.symbol, &files[0]),
                                _ => {
                                    omissions.refs(Omission::InternalDefinitionUnresolved, 1);
                                    occ.symbol.clone()
                                }
                            }
                        }
                    },
                };
                let row = ScipRefRecord {
                    caller_symbol: caller_name.clone(),
                    callee_symbol: callee_name,
                    caller_qualified: caller_qualified.clone(),
                    callee_qualified,
                    file_path: file_path.clone(),
                    line: occ_line,
                    start_col: occ_start_col,
                    end_line: occ_end_line,
                    end_col: occ_end_col,
                    ref_kind: if descriptors(&occ.symbol)
                        .and_then(|d| d.last().cloned())
                        .is_some_and(|d| {
                            overload_sets
                                .get(&(occ.range.clone(), d.name))
                                .is_some_and(|set| set.len() > 1)
                        }) {
                        "candidate".to_string()
                    } else {
                        "direct".to_string()
                    },
                };
                // scip-clang: a reference to a virtual method may run any
                // override of it (scip-clang lists each override's
                // `is_implementation` relationship to the method it
                // overrides). Each override gets a row at the same span,
                // `ref_kind = "dynamic"` (CallKind::Dynamic: resolved at run
                // time); the direct row to the declaration it names stays.
                // A call qualified by its class (`base::f()`) runs that
                // method only and gets none; so does a type (scip-clang
                // writes the same relationship from a class to its base).
                if let Some(namer) = cxx
                    .as_mut()
                    .filter(|_| last_suffix(&occ.symbol) == Some(Suffix::Method))
                {
                    let qualified_call = occ_start_col >= 2
                        && source
                            .line(file_path, usize::try_from(occ_line).unwrap_or(usize::MAX))
                            .and_then(|text| {
                                text.get(..usize::try_from(occ_start_col).ok()?)
                                    .map(|before| before.trim_end().ends_with("::"))
                            })
                            .unwrap_or(false);
                    if !qualified_call {
                        for implementation in overriders(&overrides, &occ.symbol) {
                            if implementation == *caller_qualified {
                                continue;
                            }
                            if let CxxName::Name(name) = namer.name(&implementation) {
                                refs.push(ScipRefRecord {
                                    callee_symbol: name,
                                    callee_qualified: implementation,
                                    ref_kind: "dynamic".to_string(),
                                    ..row.clone()
                                });
                            }
                        }
                    }
                }
                // scip-clang: `std::make_unique<T>(args)` and
                // `std::make_shared<T>(args)` construct a T inside the
                // standard library's template, which is not indexed, so the
                // index names only the type here. The constructor they run is
                // the one of T's written constructors whose parameters admit
                // the call's argument count; that one gets a direct row at
                // the type's span. With no such constructor (an aggregate,
                // an implicit one) there is none; with several, none is
                // guessed and the reference is counted.
                if let Some(namer) = cxx
                    .as_mut()
                    .filter(|_| last_suffix(&occ.symbol) == Some(Suffix::Type))
                {
                    let line = usize::try_from(occ_line).unwrap_or(usize::MAX);
                    let opens = source
                        .line(file_path, line)
                        .and_then(|text| text.get(..usize::try_from(occ_start_col).ok()?))
                        .is_some_and(opens_forwarding_construction);
                    let arguments = opens
                        .then(|| {
                            source.template_call_arguments(
                                file_path,
                                usize::try_from(occ_end_line).ok()?,
                                usize::try_from(occ_end_col).ok()?,
                            )
                        })
                        .flatten();
                    if let Some(arguments) = arguments {
                        let admitting: Vec<&String> = constructors
                            .get(&occ.symbol)
                            .into_iter()
                            .flatten()
                            .filter(|constructor| {
                                constructor_sites
                                    .get(*constructor)
                                    .and_then(|(path, line, col, _)| {
                                        source.parameters(path, *line, *col)
                                    })
                                    .is_some_and(|(fewest, most)| {
                                        fewest <= arguments && arguments <= most
                                    })
                            })
                            .collect();
                        match admitting.as_slice() {
                            [constructor] => {
                                if let CxxName::Name(name) = namer.name(constructor) {
                                    refs.push(ScipRefRecord {
                                        callee_symbol: name,
                                        callee_qualified: (*constructor).clone(),
                                        ..row.clone()
                                    });
                                }
                            }
                            [] => {}
                            _ => omissions.refs(Omission::ForwardedConstructorAmbiguous, 1),
                        }
                    }
                }
                refs.push(row);
            } else {
                let in_left_out_scope = left_out_scopes
                    .iter()
                    .any(|(start, end)| occ_line >= *start && occ_line <= *end);
                omissions.refs(
                    if in_left_out_scope {
                        Omission::OnlyInUnnamedScope
                    } else {
                        Omission::NoEnclosingDefinition
                    },
                    1,
                );
            }
        }
    }

    Ok(ParsedIndex {
        symbols,
        refs,
        omissions,
        documents,
    })
}

/// Format a human-readable export report.
pub fn format_export_report(summary: &ExportSummary) -> String {
    let mut out = String::new();

    if !summary.languages_exported.is_empty() {
        out.push_str(&format!(
            "Call graph available for: {}\n",
            summary.languages_exported.join(", ")
        ));
        out.push_str(&format!(
            "  {} symbols, {} references\n",
            summary.total_symbols, summary.total_refs
        ));
    }

    for skipped in &summary.languages_skipped {
        out.push_str(&format!(
            "Skipping {} call graph — {}\n  {}\n",
            skipped.language, skipped.reason, skipped.install_hint
        ));
    }

    if summary.languages_exported.is_empty() && summary.languages_skipped.is_empty() {
        out.push_str("No languages detected — call graph is empty.\n");
    }

    out
}

// ─── Tests ───────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── export_is_viable: the "never wipe on failure" policy ──

    #[test]
    fn viable_normal_full_export() {
        // Healthy re-export of a populated repo, no failures.
        assert!(export_is_viable(180_000, false, 179_500).is_ok());
    }

    #[test]
    fn viable_first_build_from_empty() {
        // First ever export: prior 0, no failure, real symbols → allowed.
        assert!(export_is_viable(50_000, false, 0).is_ok());
    }

    #[test]
    fn viable_legit_empty_repo() {
        // Nothing to index and nothing failed (e.g. empty staging, empty repo).
        assert!(export_is_viable(0, false, 0).is_ok());
    }

    #[test]
    fn refused_zero_symbols_with_exporter_failure() {
        // THE P0: a present-but-broken exporter fails at runtime → 0 symbols.
        // Must be refused regardless of prior count (protects the daemon's
        // empty-staging→rename path where prior is 0).
        assert!(export_is_viable(0, true, 0).is_err());
        assert!(export_is_viable(0, true, 189_000).is_err());
    }

    #[test]
    fn refused_populated_graph_collapsing_to_empty() {
        // Zero-from-nonzero on a full export is a wipe even with no reported
        // failure (protects the CLI live-graph path).
        assert!(export_is_viable(0, false, 189_000).is_err());
    }

    #[test]
    fn refused_catastrophic_drop_with_failure() {
        // >50% symbol loss coinciding with a failure → likely degraded export.
        assert!(export_is_viable(50_000, true, 189_000).is_err());
    }

    #[test]
    fn allowed_moderate_drop_without_failure() {
        // A real refactor deleting some code, no exporter failure → allowed
        // (we only treat a drop as suspicious when an exporter actually failed).
        assert!(export_is_viable(120_000, false, 189_000).is_ok());
    }

    #[test]
    fn allowed_drop_over_half_without_failure() {
        // Even a large drop is allowed when NO exporter failed — could be a
        // legitimate mass deletion; we don't second-guess a clean export.
        assert!(export_is_viable(1_000, false, 189_000).is_ok());
    }

    #[test]
    fn allowed_minor_drop_with_failure() {
        // A failure in one small language plus a modest overall dip (>half
        // retained) is normal partial coverage, not a wipe.
        assert!(export_is_viable(180_000, true, 189_000).is_ok());
    }

    #[test]
    fn all_exporters_not_empty() {
        assert!(!all_exporters().is_empty());
    }

    #[test]
    fn all_exporters_have_install_hints() {
        for e in all_exporters() {
            assert!(
                !e.install_hint.is_empty(),
                "Exporter {} missing install hint",
                e.language_id
            );
        }
    }

    #[test]
    fn rust_exporter_covers_rs_files() {
        let rust = all_exporters()
            .iter()
            .find(|e| e.language_id == "rust")
            .expect("rust exporter not found");
        assert!(rust.extensions.contains(&"rs"));
        assert_eq!(rust.command, "rust-analyzer");
        // config_json enables all Cargo features so treesitter-gated code appears in SCIP.
        assert!(
            rust.config_json.is_some(),
            "rust exporter must supply a config_json to enable all features"
        );
        assert!(
            rust.config_json.unwrap().contains("\"features\""),
            "rust config_json must configure cargo features"
        );
        // args must reference {config} so the temp config file path is substituted.
        assert!(
            rust.args.contains(&"{config}"),
            "rust exporter args must contain {{config}} placeholder"
        );
    }

    #[test]
    fn typescript_exporter_covers_ts_tsx() {
        let ts = all_exporters()
            .iter()
            .find(|e| e.language_id == "typescript")
            .expect("typescript exporter not found");
        assert!(ts.extensions.contains(&"ts"));
        assert!(ts.extensions.contains(&"tsx"));
        assert!(ts.extensions.contains(&"js"));
        assert!(ts.extensions.contains(&"jsx"));
    }

    // ── scip-clang (past upstream, 2026-12-04) ──

    fn cpp_exporter() -> &'static ScipExporterConfig {
        all_exporters()
            .iter()
            .find(|e| e.language_id == "cpp")
            .expect("cpp exporter not found")
    }

    #[test]
    fn cpp_exporter_covers_c_and_cpp_files() {
        let cpp = cpp_exporter();
        assert_eq!(cpp.command, "scip-clang");
        for ext in ["c", "h", "cc", "cpp", "cxx", "hpp", "hh"] {
            assert!(cpp.extensions.contains(&ext), "cpp exporter misses .{ext}");
            let hit = exporters_covering(&std::iter::once(ext.to_string()).collect());
            assert_eq!(hit.len(), 1, "exactly one exporter declares .{ext}");
            assert_eq!(hit[0].command, "scip-clang");
        }
    }

    #[test]
    fn cpp_exporter_command_line_names_the_compdb_and_the_output() {
        let args = exporter_args(
            cpp_exporter(),
            "/out/cpp-src.scip",
            "",
            "/src/build/compile_commands.json",
        );
        assert_eq!(
            args,
            vec![
                "--compdb-path=/src/build/compile_commands.json".to_string(),
                "--index-output-path=/out/cpp-src.scip".to_string(),
                "--show-compiler-diagnostics".to_string(),
            ]
        );
    }

    /// scip-clang's workers share one stderr, so their diagnostics can
    /// interleave; a count of the markers holds, and a header's name is
    /// kept only where it reads whole.
    #[test]
    fn compiler_diagnostics_count_errors_and_the_headers_not_found() {
        let stderr = concat!(
            "[1/3] Indexed /src/a.cpp\n",
            "/src/virtgpu.h:24:10: fatal error: 'venus_hw.h' file not found\n",
            "/src/x.h:3:1: error: unknown type name 'foo_t'\n",
            "/src/b.cpp:1:10: fatal error: 'venus_hw.h' file not found\n",
            "/src/c.cpp:2:10: fatal err/src/d.h:9:9: error: use of undeclared identifier 'x'\n",
            "or: 'ui.h' file not found\n",
            "error: option '-mmma' cannot be specified with 'ppc64le'\n",
            "Finished indexing 3 translation units (num errored TUs: 0).\n",
        );
        let found = compiler_diagnostics(stderr);
        assert_eq!(found.fatal_errors, 3);
        assert_eq!(found.compiler_errors, 5);
        assert_eq!(
            found.headers_not_found.into_iter().collect::<Vec<_>>(),
            vec![("venus_hw.h".to_string(), 2)]
        );
    }

    #[test]
    fn every_compdb_is_found_root_first_then_build_directories_by_name() {
        let dir = tempfile::tempdir().unwrap();
        assert!(find_compdbs(dir.path()).is_empty());
        for build in ["build", "build-vulkan", "build-aarch64", "other"] {
            std::fs::create_dir(dir.path().join(build)).unwrap();
            std::fs::write(dir.path().join(build).join("compile_commands.json"), "[]").unwrap();
        }
        std::fs::create_dir(dir.path().join("build-empty")).unwrap();
        std::fs::write(dir.path().join("compile_commands.json"), "[]").unwrap();
        let found: Vec<(String, std::path::PathBuf)> = find_compdbs(dir.path());
        let names: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
        // `other/` is no build directory; `build-empty/` holds no database.
        assert_eq!(
            names,
            vec!["root", "build", "build-aarch64", "build-vulkan"]
        );
        assert_eq!(
            found[2].1,
            dir.path().join("build-aarch64/compile_commands.json")
        );
    }

    /// Two configurations of one file: their shared rows collapse to one per
    /// address, a symbol the second qualifies differently is mapped to the
    /// first's name in the second's references, a row only the second holds
    /// is added, and a numbered local is made unique per configuration.
    #[test]
    fn configurations_merge_to_one_row_per_address() {
        let symbol = |q: &str, name: &str, line: i32| ScipSymbolRecord {
            name: name.into(),
            qualified_name: q.into(),
            kind: "unknown".into(),
            file_path: "a.c".into(),
            line_start: line,
            line_end: line + 2,
            language: "C".into(),
        };
        let reference = |caller_q: &str, callee_q: &str, callee: &str, line: i32| ScipRefRecord {
            caller_symbol: "f".into(),
            callee_symbol: callee.into(),
            caller_qualified: caller_q.into(),
            callee_qualified: callee_q.into(),
            file_path: "a.c".into(),
            line,
            start_col: 2,
            end_line: line,
            end_col: 5,
            ref_kind: "direct".into(),
        };
        let mut merge = ConfigurationMerge::default();
        let mut x86 = ConfigurationCoverage {
            name: "build".into(),
            ..Default::default()
        };
        merge.add(
            &mut x86,
            vec![
                symbol("cxx . . $ f(aa).", "f", 1),
                symbol("cxx . . $ g(cc).", "g", 9),
                // A class's implicit constructors share its line: two
                // symbols at one address in one configuration, both kept.
                symbol("cxx . . $ S#S(01).", "S", 20),
                symbol("cxx . . $ S#S(02).", "S", 20),
            ],
            vec![reference("cxx . . $ f(aa).", "cxx . . $ g(cc).", "g", 2)],
        );
        let mut arm = ConfigurationCoverage {
            name: "build-aarch64".into(),
            ..Default::default()
        };
        merge.add(
            &mut arm,
            // `f` again, hashed differently; `h` only here, inside an #if.
            vec![
                symbol("cxx . . $ f(bb).", "f", 1),
                symbol("cxx . . $ h(dd).", "h", 5),
                // The same two again; a third, hashed differently, is not
                // mapped onto either (two stand there): it is kept.
                symbol("cxx . . $ S#S(01).", "S", 20),
                symbol("cxx . . $ S#S(02).", "S", 20),
                symbol("cxx . . $ S#S(03).", "S", 20),
            ],
            vec![
                reference("cxx . . $ f(bb).", "cxx . . $ g(cc).", "g", 2),
                reference("cxx . . $ f(bb).", "cxx . . $ h(dd).", "h", 3),
                reference("cxx . . $ f(bb).", "local 4", "n", 3),
            ],
        );
        let names: Vec<&str> = merge.symbols.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["f", "g", "S", "S", "h", "S"]);
        let edges: Vec<(&str, &str)> = merge
            .refs
            .iter()
            .map(|r| (r.caller_qualified.as_str(), r.callee_qualified.as_str()))
            .collect();
        assert_eq!(
            edges,
            vec![
                ("cxx . . $ f(aa).", "cxx . . $ g(cc)."),
                ("cxx . . $ f(aa).", "cxx . . $ h(dd)."),
                ("cxx . . $ f(aa).", "local 4 @build-aarch64"),
            ]
        );
        assert_eq!((x86.symbols_added, x86.refs_added), (4, 1));
        assert_eq!(
            (
                arm.symbols_added,
                arm.symbols_collapsed,
                arm.refs_added,
                arm.refs_collapsed
            ),
            (2, 3, 2, 1)
        );
    }

    /// Test B run 2, class 2. Inside a template, scip-clang writes a call
    /// whose overload is not resolved there (`read(x)`) as a reference to
    /// each overload, all at one span (as it wrote them for probe4's
    /// `reader::read`). Each one stands; another configuration's copies,
    /// hashed differently, collapse onto them in order.
    #[test]
    fn every_overload_a_call_names_at_one_span_stands() {
        let reference = |callee_q: &str| ScipRefRecord {
            caller_symbol: "get".into(),
            callee_symbol: "read".into(),
            caller_qualified: "cxx . . $ reader#get(5f).".into(),
            callee_qualified: callee_q.into(),
            file_path: "io.h".into(),
            line: 7,
            start_col: 43,
            end_line: 7,
            end_col: 47,
            ref_kind: "direct".into(),
        };
        let mut merge = ConfigurationMerge::default();
        let mut x86 = ConfigurationCoverage {
            name: "build".into(),
            ..Default::default()
        };
        merge.add(
            &mut x86,
            vec![],
            vec![
                reference("cxx . . $ reader#read(2a)."),
                reference("cxx . . $ reader#read(80)."),
                reference("cxx . . $ reader#read(ef)."),
                reference("cxx . . $ reader#read(80)."),
            ],
        );
        let mut arm = ConfigurationCoverage {
            name: "build-aarch64".into(),
            ..Default::default()
        };
        merge.add(
            &mut arm,
            vec![],
            vec![
                reference("cxx . . $ reader#read(2b)."),
                reference("cxx . . $ reader#read(81)."),
                reference("cxx . . $ reader#read(e0)."),
            ],
        );
        let callees: Vec<&str> = merge
            .refs
            .iter()
            .map(|r| r.callee_qualified.as_str())
            .collect();
        assert_eq!(
            callees,
            vec![
                "cxx . . $ reader#read(2a).",
                "cxx . . $ reader#read(80).",
                "cxx . . $ reader#read(ef).",
            ]
        );
        assert_eq!((x86.refs_added, x86.refs_collapsed), (3, 1));
        assert_eq!((arm.refs_added, arm.refs_collapsed), (0, 3));
    }

    /// Test B run 2, class 3. `std::make_unique<T>(args)` constructs a T
    /// inside the standard library's template, which scip-clang does not
    /// index: the index names only the type at the call (as it did for
    /// probe4's `impl`). The constructor whose parameters admit the
    /// argument count gets a direct row there; an implicit constructor (at
    /// the class's name) is no candidate; with two admitting, none is
    /// guessed and the reference is counted.
    #[test]
    fn a_forwarded_construction_reaches_the_constructor_its_arguments_select() {
        use crate::scip_proto::Document;
        let dir = tempfile::tempdir().unwrap();
        let at = write_source(
            dir.path(),
            "io.cpp",
            concat!(
                "struct impl {\n",
                "    explicit impl(int k, int scale = 1) : k(k * scale) {}\n",
                "    impl(const char * name, int a, int b) : k(a + b) {}\n",
                "    int k;\n",
                "};\n",
                "struct pair { pair(int a) {} pair(long b) {} };\n",
                "void use() {\n",
                "    auto one = std::make_unique<impl>(3);\n",
                "    auto two = std::make_shared<impl>(\"x\", 1, 2);\n",
                "    auto three = std::make_unique<pair>(4);\n",
                "    auto four = std::make_unique<impl>(1, 2, 3, 4);\n",
                "}\n",
            ),
        );
        let impl_ = "cxx . . $ impl#";
        let by_int = "cxx . . $ impl#impl(d4f7).";
        let by_name = "cxx . . $ impl#impl(a1b2).";
        let copy = "cxx . . $ impl#impl(c0c0).";
        let pair = "cxx . . $ pair#";
        let pair_int = "cxx . . $ pair#pair(1111).";
        let pair_long = "cxx . . $ pair#pair(2222).";
        let use_ = "cxx . . $ use(9999).";
        let documents = vec![Document {
            language: "C++".into(),
            relative_path: "io.cpp".into(),
            occurrences: vec![
                occurrence(impl_, at("impl"), vec![], true),
                occurrence(copy, at("impl"), vec![], true),
                occurrence(by_int, at("explicit impl|impl"), vec![], true),
                occurrence(by_name, at("impl(const|impl"), vec![], true),
                occurrence(pair, at("pair"), vec![], true),
                occurrence(pair_int, at("pair(int|pair"), vec![], true),
                occurrence(pair_long, at("pair(long|pair"), vec![], true),
                occurrence(use_, at("use"), vec![], true),
                occurrence(impl_, at("unique<impl>(3|impl"), vec![], false),
                occurrence(impl_, at("shared<impl|impl"), vec![], false),
                occurrence(pair, at("unique<pair|pair"), vec![], false),
                occurrence(impl_, at("unique<impl>(1|impl"), vec![], false),
            ],
            symbols: vec![
                information(impl_),
                information(by_int),
                information(by_name),
                information(copy),
                information(pair),
                information(pair_int),
                information(pair_long),
                information(use_),
            ],
        }];
        let (_, refs, omissions) = parse_index(dir.path(), documents, CPP_LANGUAGE);
        let in_use: Vec<_> = edges(&refs).into_iter().filter(|e| e.2 == "use").collect();
        assert_eq!(
            in_use,
            vec![
                edge(&at("unique<impl>(3|impl"), "use", "impl", impl_, "direct"),
                edge(&at("unique<impl>(3|impl"), "use", "impl", by_int, "direct"),
                edge(&at("shared<impl|impl"), "use", "impl", impl_, "direct"),
                edge(&at("shared<impl|impl"), "use", "impl", by_name, "direct"),
                edge(&at("unique<pair|pair"), "use", "pair", pair, "direct"),
                edge(&at("unique<impl>(1|impl"), "use", "impl", impl_, "direct"),
            ]
        );
        let ambiguous = omissions
            .0
            .get("forwarded-constructor-ambiguous")
            .copied()
            .unwrap_or_default();
        assert_eq!(ambiguous.refs, 1);
    }

    /// Test B run 3, class 1. scip-clang gives two files' distinct `static
    /// int helper(void)` one symbol, and an external `helper` elsewhere the
    /// same. Each internal definition is qualified by its file; a reference
    /// names the one its file can see (its own, or one in a header it
    /// includes), and with none visible the external one.
    #[test]
    fn a_reference_reaches_the_internal_definition_its_file_can_see() {
        use crate::scip_proto::Document;
        let dir = tempfile::tempdir().unwrap();
        let h = write_source(
            dir.path(),
            "h.h",
            "static inline int twice(int x) { return 2 * x; }\n",
        );
        let a = write_source(
            dir.path(),
            "a.c",
            // A comment on the line before says nothing about linkage.
            "#include \"h.h\"\n// counts once\nstatic int helper(void) { return 1; }\nint fa(void) { return helper() + twice(1); }\n",
        );
        let b = write_source(
            dir.path(),
            "b.c",
            "static int\nhelper(void) { return 2; }\nint fb(void) { return helper(); }\n",
        );
        let f = write_source(dir.path(), "fallback.c", "int helper(void) { return 3; }\n");
        let d = write_source(
            dir.path(),
            "d.c",
            "int helper(void);\nint fd(void) { return helper(); }\n",
        );
        let helper = "cxx . . $ helper(b126dc7c1de90089).";
        let twice = "cxx . . $ twice(9b79fb6aee4c0440).";
        let fa = "cxx . . $ fa(b126dc7c1de90089).";
        let fb = "cxx . . $ fb(b126dc7c1de90089).";
        let fd = "cxx . . $ fd(b126dc7c1de90089).";
        let file = |p: &str| format!("cxx . . $ `<file>/{p}`/");
        let document = |path: &str, occurrences, symbols| Document {
            language: "C".into(),
            relative_path: path.into(),
            occurrences,
            symbols,
        };
        let documents = vec![
            document(
                "h.h",
                vec![
                    occurrence(&file("h.h"), vec![0, 0, 1], vec![], true),
                    occurrence(twice, h("twice"), vec![], true),
                ],
                vec![information(twice)],
            ),
            document(
                "a.c",
                vec![
                    occurrence(&file("a.c"), vec![0, 0, 1], vec![], true),
                    occurrence(&file("h.h"), a("h.h"), vec![], false),
                    occurrence(helper, a("helper"), vec![], true),
                    occurrence(fa, a("fa"), vec![], true),
                    occurrence(helper, a("return helper|helper"), vec![], false),
                    occurrence(twice, a("twice"), vec![], false),
                ],
                vec![information(helper), information(fa)],
            ),
            document(
                "b.c",
                vec![
                    occurrence(&file("b.c"), vec![0, 0, 1], vec![], true),
                    occurrence(helper, b("helper"), vec![], true),
                    occurrence(fb, b("fb"), vec![], true),
                    occurrence(helper, b("return helper|helper"), vec![], false),
                ],
                vec![information(helper), information(fb)],
            ),
            document(
                "fallback.c",
                vec![
                    occurrence(&file("fallback.c"), vec![0, 0, 1], vec![], true),
                    occurrence(helper, f("helper"), vec![], true),
                ],
                vec![information(helper)],
            ),
            document(
                "d.c",
                vec![
                    occurrence(&file("d.c"), vec![0, 0, 1], vec![], true),
                    occurrence(helper, d("helper"), vec![], false),
                    occurrence(fd, d("fd"), vec![], true),
                    occurrence(helper, d("return helper|helper"), vec![], false),
                ],
                vec![information(fd)],
            ),
        ];
        let (symbols, refs, omissions) = parse_index(dir.path(), documents, CPP_LANGUAGE);
        let defined: Vec<(&str, &str)> = symbols
            .iter()
            .filter(|s| s.name == "helper" || s.name == "twice")
            .map(|s| (s.file_path.as_str(), s.qualified_name.as_str()))
            .collect();
        assert_eq!(
            defined,
            vec![
                ("h.h", "cxx . . $ `<file>/h.h`/twice(9b79fb6aee4c0440)."),
                ("a.c", "cxx . . $ `<file>/a.c`/helper(b126dc7c1de90089)."),
                ("b.c", "cxx . . $ `<file>/b.c`/helper(b126dc7c1de90089)."),
                ("fallback.c", helper),
            ]
        );
        let calls: Vec<(&str, &str, &str)> = refs
            .iter()
            .filter(|r| r.callee_symbol == "helper" || r.callee_symbol == "twice")
            .map(|r| {
                (
                    r.file_path.as_str(),
                    r.caller_symbol.as_str(),
                    r.callee_qualified.as_str(),
                )
            })
            .collect();
        assert_eq!(
            calls,
            vec![
                (
                    "a.c",
                    "fa",
                    "cxx . . $ `<file>/a.c`/helper(b126dc7c1de90089)."
                ),
                (
                    "a.c",
                    "fa",
                    "cxx . . $ `<file>/h.h`/twice(9b79fb6aee4c0440)."
                ),
                (
                    "b.c",
                    "fb",
                    "cxx . . $ `<file>/b.c`/helper(b126dc7c1de90089)."
                ),
                ("d.c", "d.c", helper),
                ("d.c", "fd", helper),
            ]
        );
        assert!(!omissions.0.contains_key("internal-definition-unresolved"));
        // The file scope is in the SCIP grammar, so a reader classifying by
        // the descriptor still sees a function (Test B run 4's note: a
        // suffix after the descriptor hid that).
        assert_eq!(
            crate::descriptor::descriptor_kind(&in_file_scope(helper, "src/a.c")),
            crate::descriptor::DescriptorKind::Function
        );
        assert_eq!(
            crate::descriptor::leaf_name(&in_file_scope(helper, "src/a.c")),
            crate::descriptor::leaf_name(helper)
        );
    }

    /// Test B run 4, class 2. One call resolves to `f(int64_t)` in one
    /// configuration and to `f(long)` in another, whose types differ: both
    /// overloads are stored (the second configuration's hashes map onto
    /// them by address), and the call stands as a reference to each. A
    /// callee no stored row names still collapses onto the earlier
    /// configuration's row at its span.
    #[test]
    fn a_call_resolved_to_another_overload_in_another_configuration_reaches_both() {
        let symbol = |q: &str, line: i32| ScipSymbolRecord {
            name: "f".into(),
            qualified_name: q.into(),
            kind: "unknown".into(),
            file_path: "a.cpp".into(),
            line_start: line,
            line_end: line,
            language: "C++".into(),
        };
        let call = |callee_q: &str, callee: &str, col: i32| ScipRefRecord {
            caller_symbol: "g".into(),
            callee_symbol: callee.into(),
            caller_qualified: "cxx . . $ g(00).".into(),
            callee_qualified: callee_q.into(),
            file_path: "a.cpp".into(),
            line: 9,
            start_col: col,
            end_line: 9,
            end_col: col + 1,
            ref_kind: "direct".into(),
        };
        let mut merge = ConfigurationMerge::default();
        let mut x86 = ConfigurationCoverage {
            name: "build".into(),
            ..Default::default()
        };
        merge.add(
            &mut x86,
            vec![symbol("cxx . . $ f(a1).", 1), symbol("cxx . . $ f(a2).", 2)],
            vec![
                call("cxx . . $ f(a1).", "f", 4),
                call("cxx . . $ printf(e1).", "printf", 8),
            ],
        );
        let mut arm = ConfigurationCoverage {
            name: "build-armv7".into(),
            ..Default::default()
        };
        merge.add(
            &mut arm,
            vec![symbol("cxx . . $ f(b1).", 1), symbol("cxx . . $ f(b2).", 2)],
            vec![
                call("cxx . . $ f(b2).", "f", 4),
                call("cxx . . $ printf(e2).", "printf", 8),
            ],
        );
        let callees: Vec<&str> = merge
            .refs
            .iter()
            .map(|r| r.callee_qualified.as_str())
            .collect();
        assert_eq!(
            callees,
            vec![
                "cxx . . $ f(a1).",
                "cxx . . $ printf(e1).",
                "cxx . . $ f(a2)."
            ]
        );
        assert_eq!((arm.refs_added, arm.refs_collapsed), (1, 1));
    }

    /// Test B run 3, class 2. Where scip-clang wrote several methods of one
    /// name at one range (a call it did not resolve inside a template),
    /// each row is a `candidate`; one method at a range is `direct`. The
    /// rule: an overload's references are its direct rows; its candidate
    /// rows are calls that may reach it.
    #[test]
    fn an_unresolved_overload_set_is_written_as_candidates() {
        use crate::scip_proto::Document;
        let dir = tempfile::tempdir().unwrap();
        let at = write_source(
            dir.path(),
            "io.h",
            "struct reader {\n  template <typename T> T get() { T t{}; read(t); return t; }\n  void use() { int a = 0; read(a); }\n};\n",
        );
        let by_int = "cxx . . $ reader#read(2a).";
        let by_string = "cxx . . $ reader#read(80).";
        let get = "cxx . . $ reader#get(5f).";
        let use_ = "cxx . . $ reader#use(b1).";
        let documents = vec![Document {
            language: "C++".into(),
            relative_path: "io.h".into(),
            occurrences: vec![
                occurrence("cxx . . $ reader#", at("reader"), vec![], true),
                occurrence(get, at("get"), vec![], true),
                occurrence(by_int, at("read(t)|read"), vec![], false),
                occurrence(by_string, at("read(t)|read"), vec![], false),
                occurrence(use_, at("use"), vec![], true),
                occurrence(by_int, at("read(a)|read"), vec![], false),
            ],
            symbols: vec![information(get), information(use_)],
        }];
        let (_, refs, _) = parse_index(dir.path(), documents, CPP_LANGUAGE);
        assert_eq!(
            edges(&refs),
            vec![
                edge(&at("read(t)|read"), "get", "read", by_int, "candidate"),
                edge(&at("read(t)|read"), "get", "read", by_string, "candidate"),
                edge(&at("read(a)|read"), "use", "read", by_int, "direct"),
            ]
        );
    }

    /// A C tree with no compilation database is reported skipped, with the
    /// reason, and the exporter is never spawned: its path does not exist,
    /// so a spawn would have returned an Io error instead of Ok.
    #[tokio::test]
    async fn a_c_tree_without_a_compdb_is_skipped_with_the_reason() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("src");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("main.c"), "int main(void) { return 0; }\n").unwrap();
        let resolved = ResolvedExporter {
            config: cpp_exporter(),
            path: dir.path().join("no-such-scip-clang"),
            via: crate::tool_path::ResolvedVia::ProcessPath,
        };
        let mut summary = ExportSummary::default();
        let Collected {
            symbols,
            refs,
            omissions,
            ..
        } = run_exporters_collect(
            std::slice::from_ref(&resolved),
            std::slice::from_ref(&root),
            &dir.path().join("out"),
            &|_| {},
            &mut summary,
        )
        .await
        .expect("a missing compdb is a skip, not an error");
        assert!(symbols.is_empty() && refs.is_empty() && omissions.is_empty());
        assert!(summary.languages_exported.is_empty());
        assert_eq!(summary.languages_skipped.len(), 1);
        let skipped = &summary.languages_skipped[0];
        assert_eq!(skipped.language, "cpp (src)");
        assert!(
            skipped
                .reason
                .contains("scip-clang needs a compilation database")
                && skipped.reason.contains("build-*/compile_commands.json"),
            "reason: {}",
            skipped.reason
        );
    }

    /// A small index in scip-clang's spelling: a function calling a macro,
    /// reading a local, and naming its file scope; the file scope symbol
    /// itself has no definition occurrence, as scip-clang writes it.
    fn scip_clang_shaped_index(root: &Path) -> std::path::PathBuf {
        use crate::scip_proto::{
            Document, Index, Metadata, Occurrence, SymbolInformation, SymbolRole,
        };
        std::fs::write(
            root.join("a.c"),
            "#define MAX(a, b) ((a) > (b) ? (a) : (b))\nint f(int x) {\n  return MAX(x, 1);\n  assert(x); }\nint g = NULL;\nnamespace { int k = NULL; }\n",
        )
        .unwrap();
        // scip-clang's spelling of a system header's macro and a built-in's.
        let external = "cxx . . $ `<external>/4398592474888995393/assert.h:74:11`!";
        let built_in = "cxx . . $ `<built-in>:8:9`!";
        let anonymous = "cxx . . $ `$anonymous_namespace_a.c`/";
        let f = "cxx . . $ f(9f86d081884c7d65).";
        let mac = "cxx . . $ `a.c:1:9`!";
        let file_scope = "cxx . . $ `<file>/a.c`/";
        let def = |symbol: &str, range: Vec<i32>, enclosing: Vec<i32>| Occurrence {
            range,
            symbol: symbol.into(),
            symbol_roles: SymbolRole::DEFINITION,
            enclosing_range: enclosing,
            ..Default::default()
        };
        let use_at = |symbol: &str, range: Vec<i32>| Occurrence {
            range,
            symbol: symbol.into(),
            ..Default::default()
        };
        let info = |symbol: &str| SymbolInformation {
            symbol: symbol.as_bytes().to_vec(),
            ..Default::default()
        };
        let index = Index {
            metadata: Some(Metadata {
                project_root: format!("file://{}", root.display()),
                ..Default::default()
            }),
            documents: vec![Document {
                language: "C".into(),
                relative_path: "a.c".into(),
                occurrences: vec![
                    def(mac, vec![0, 8, 11], vec![0, 0, 0, 41]),
                    def(f, vec![1, 4, 5], vec![1, 0, 3, 15]),
                    // The parameter `x`, scip-clang's `local 0`.
                    def("local 0", vec![1, 10, 11], vec![]),
                    use_at(mac, vec![2, 9, 12]),
                    use_at("local 0", vec![2, 13, 14]),
                    use_at(file_scope, vec![1, 0, 1]),
                    use_at(external, vec![3, 2, 8]),
                    use_at(built_in, vec![4, 8, 12]),
                    def(anonymous, vec![5, 0, 9], vec![5, 0, 5, 27]),
                    use_at(built_in, vec![5, 20, 24]),
                ],
                symbols: vec![info(mac), info(f), info(file_scope), info(anonymous)],
            }],
            ..Default::default()
        };
        let path = root.join("index.scip");
        std::fs::write(&path, index.encode_to_vec()).unwrap();
        path
    }

    #[test]
    fn a_scip_clang_index_is_named_by_the_grammar_and_leaves_out_what_has_no_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = scip_clang_shaped_index(dir.path());
        let (symbols, refs, omissions) = parse_scip_file_counted(&path, CPP_LANGUAGE).unwrap();
        let names: Vec<&str> = symbols.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["MAX", "f"]);
        let edges: Vec<(&str, &str)> = refs
            .iter()
            .map(|r| (r.caller_symbol.as_str(), r.callee_symbol.as_str()))
            .collect();
        // Caller and callee spelled as `symbols.name` spells them; the local
        // is named by its definition token (`x`); a system header's macro is
        // named by its token where it is used; the file scope is no row.
        assert_eq!(edges, vec![("f", "MAX"), ("f", "x"), ("f", "assert")]);
        let file_scope = omissions.0.get("file-scope").copied().unwrap_or_default();
        assert_eq!((file_scope.symbols, file_scope.refs), (1, 1));
        // The built-in macro used at file scope has no caller, and the one in
        // the anonymous namespace only an unnamed one: each counted.
        let count = |why: &str| {
            let rows = omissions.0.get(why).copied().unwrap_or_default();
            (rows.symbols, rows.refs)
        };
        assert_eq!(count("no-enclosing-definition"), (0, 1));
        assert_eq!(count("only-in-unnamed-scope"), (0, 1));
        assert_eq!(count("anonymous-namespace"), (1, 0));
    }

    /// The same index read as any other exporter's is named exactly as
    /// upstream names it, and nothing is left out.
    #[test]
    fn another_exporters_index_is_named_as_upstream_names_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = scip_clang_shaped_index(dir.path());
        let (symbols, refs, omissions) = parse_scip_file_counted(&path, "rust").unwrap();
        let names: Vec<String> = symbols.iter().map(|s| s.name.clone()).collect();
        // Global symbols keep upstream's names. The file scope has no
        // definition occurrence: upstream stored it at (0, 0); it is left
        // out and counted, for this indexer as for scip-clang.
        let upstream: Vec<String> = [
            "cxx . . $ `a.c:1:9`!",
            "cxx . . $ f(9f86d081884c7d65).",
            "cxx . . $ `$anonymous_namespace_a.c`/",
        ]
        .iter()
        .map(|s| crate::scip_proto::extract_symbol_name(s))
        .collect();
        assert_eq!(names, upstream);
        let no_definition = omissions
            .0
            .get("no-definition-in-repo")
            .copied()
            .unwrap_or_default();
        assert_eq!((no_definition.symbols, no_definition.refs), (1, 0));
        // Upstream's rule: every reference inside some definition is a row
        // (here the anonymous namespace is the last one's caller); the one at
        // file scope is dropped, and nothing counts it. The local is named by
        // its token, as for every indexer.
        assert_eq!(refs.len(), 5);
        assert_eq!(refs[1].callee_symbol, "x");
        assert_eq!(refs[1].callee_qualified, "local 0");
        assert_eq!(
            format!("{:?}", parse_scip_file(&path, "rust").unwrap()),
            format!("{:?}", (symbols, refs))
        );
    }

    /// An index shaped like scip-python's: locals listed as symbols with
    /// definitions, one local whose range covers no identifier, and a symbol
    /// listed with no definition occurrence in the document.
    #[test]
    fn locals_are_named_by_their_token_and_no_row_is_stored_at_a_false_address() {
        use crate::scip_proto::{
            Document, Index, Metadata, Occurrence, SymbolInformation, SymbolRole,
        };
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("m.py"),
            "def f(total):\n    count = total\n    return count or g()\n",
        )
        .unwrap();
        let f = "scip-python python m 0.1 m/f().";
        let gone = "scip-python python m 0.1 m/g().";
        let def = |symbol: &str, range: Vec<i32>| Occurrence {
            range,
            symbol: symbol.into(),
            symbol_roles: SymbolRole::DEFINITION,
            ..Default::default()
        };
        let use_at = |symbol: &str, range: Vec<i32>| Occurrence {
            range,
            symbol: symbol.into(),
            ..Default::default()
        };
        let info = |symbol: &str| SymbolInformation {
            symbol: symbol.as_bytes().to_vec(),
            ..Default::default()
        };
        let index = Index {
            metadata: Some(Metadata {
                project_root: format!("file://{}", dir.path().display()),
                ..Default::default()
            }),
            documents: vec![Document {
                language: "python".into(),
                relative_path: "m.py".into(),
                occurrences: vec![
                    Occurrence {
                        enclosing_range: vec![0, 0, 2, 16],
                        ..def(f, vec![0, 4, 5])
                    },
                    def("local 0", vec![0, 6, 11]),
                    def("local 1", vec![1, 4, 9]),
                    // A definition range on `= ` covers no identifier.
                    def("local 2", vec![1, 10, 12]),
                    use_at("local 0", vec![1, 12, 17]),
                    use_at("local 1", vec![2, 11, 16]),
                    // Neither the definition nor this range covers a name.
                    use_at("local 2", vec![2, 10, 12]),
                    // No definition here (as scip-python lists an imported
                    // name): spelled by its token at the reference.
                    use_at("local 9", vec![0, 6, 11]),
                    use_at(gone, vec![2, 20, 21]),
                ],
                symbols: vec![
                    info(f),
                    info("local 0"),
                    info("local 1"),
                    info("local 2"),
                    info(gone),
                ],
            }],
            ..Default::default()
        };
        let path = dir.path().join("index.scip");
        std::fs::write(&path, index.encode_to_vec()).unwrap();

        let (symbols, refs, omissions) = parse_scip_file_counted(&path, "python").unwrap();
        let rows: Vec<(&str, &str, i32)> = symbols
            .iter()
            .map(|s| (s.name.as_str(), s.qualified_name.as_str(), s.line_start))
            .collect();
        assert_eq!(
            rows,
            vec![
                ("f", f, 0),
                ("total", "local 0", 0),
                ("count", "local 1", 1)
            ]
        );
        let edges: Vec<(&str, &str, &str)> = refs
            .iter()
            .map(|r| {
                (
                    r.caller_symbol.as_str(),
                    r.callee_symbol.as_str(),
                    r.callee_qualified.as_str(),
                )
            })
            .collect();
        // The reference to `g` keeps its row, named as upstream names it; the
        // undefined local is spelled by its own token; the local no range
        // names is left out.
        assert_eq!(
            edges,
            vec![
                ("f", "total", "local 0"),
                ("f", "count", "local 1"),
                ("f", "total", "local 9"),
                ("f", "g", gone)
            ]
        );
        let count = |why: &str| {
            let rows = omissions.0.get(why).copied().unwrap_or_default();
            (rows.symbols, rows.refs)
        };
        assert_eq!(count("local-without-name"), (1, 1));
        assert_eq!(count("no-definition-in-repo"), (1, 0));
        assert!(symbols
            .iter()
            .all(|s| !s.name.is_empty() && !s.name.starts_with("local ")));
    }

    /// Write `index` for a project rooted at `root` and parse it.
    fn parse_index(
        root: &Path,
        documents: Vec<crate::scip_proto::Document>,
        language_id: &str,
    ) -> (Vec<ScipSymbolRecord>, Vec<ScipRefRecord>, Omissions) {
        use crate::scip_proto::{Index, Metadata};
        let index = Index {
            metadata: Some(Metadata {
                project_root: format!("file://{}", root.display()),
                ..Default::default()
            }),
            documents,
            ..Default::default()
        };
        let path = root.join("index.scip");
        std::fs::write(&path, index.encode_to_vec()).unwrap();
        parse_scip_file_counted(&path, language_id).unwrap()
    }

    fn occurrence(
        symbol: &str,
        range: Vec<i32>,
        enclosing: Vec<i32>,
        definition: bool,
    ) -> crate::scip_proto::Occurrence {
        crate::scip_proto::Occurrence {
            range,
            symbol: symbol.into(),
            symbol_roles: if definition {
                crate::scip_proto::SymbolRole::DEFINITION
            } else {
                0
            },
            enclosing_range: enclosing,
            ..Default::default()
        }
    }

    fn information(symbol: &str) -> crate::scip_proto::SymbolInformation {
        crate::scip_proto::SymbolInformation {
            symbol: symbol.as_bytes().to_vec(),
            ..Default::default()
        }
    }

    /// scip-python's modules: named by the last part of their path, kept at
    /// (0, 0) only where that line holds the name; references to a module
    /// and to its namespace spelled the same way, never `__init__:` or "".
    #[test]
    fn a_python_module_is_named_by_its_path_and_kept_only_where_its_name_is_written() {
        use crate::scip_proto::Document;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("m.py"), "import os\nfrom pkg import base\n").unwrap();
        std::fs::write(dir.path().join("gguf.py"), "# gguf: the file format\n").unwrap();
        let m = "scip-python python p 0.1 m/__init__:";
        let gguf = "scip-python python p 0.1 gguf/__init__:";
        let os = "scip-python python python-stdlib 3.8 os/__init__:";
        let base = "scip-python python p 0.1 `pkg.base`/";
        let documents = vec![
            Document {
                language: "python".into(),
                relative_path: "m.py".into(),
                occurrences: vec![
                    occurrence(m, vec![0, 0, 0], vec![0, 0, 2, 0], true),
                    occurrence(os, vec![0, 7, 9], vec![], false),
                    occurrence(base, vec![1, 16, 20], vec![], false),
                ],
                symbols: vec![information(m)],
            },
            Document {
                language: "python".into(),
                relative_path: "gguf.py".into(),
                occurrences: vec![occurrence(gguf, vec![0, 0, 0], vec![0, 0, 1, 0], true)],
                symbols: vec![information(gguf)],
            },
        ];
        let (symbols, refs, omissions) = parse_index(dir.path(), documents, "python");
        let rows: Vec<(&str, &str, i32)> = symbols
            .iter()
            .map(|s| (s.name.as_str(), s.file_path.as_str(), s.line_start))
            .collect();
        // `m` is not written on m.py's first line; `gguf` is on gguf.py's.
        assert_eq!(rows, vec![("gguf", "gguf.py", 0)]);
        let edges: Vec<(&str, &str)> = refs
            .iter()
            .map(|r| (r.caller_symbol.as_str(), r.callee_symbol.as_str()))
            .collect();
        assert_eq!(edges, vec![("m", "os"), ("m", "base")]);
        let left_out = omissions
            .0
            .get("module-name-not-at-definition")
            .copied()
            .unwrap_or_default();
        assert_eq!((left_out.symbols, left_out.refs), (1, 0));
    }

    /// A local declared inside a macro's expansion is defined, in
    /// scip-clang's index, at the macro's name. It is named by its token at a
    /// reference outside any macro, never by the macro's name.
    #[test]
    fn a_local_declared_by_a_macro_is_named_where_it_is_used() {
        use crate::scip_proto::Document;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("a.c"),
            "#define LOCALS int n_embd = 4;\nint f(void) {\n  LOCALS\n  return n_embd; }\n",
        )
        .unwrap();
        let f = "cxx . . $ f(9f86d081884c7d65).";
        let locals = "cxx . . $ `a.c:1:9`!";
        let documents = vec![Document {
            language: "C".into(),
            relative_path: "a.c".into(),
            occurrences: vec![
                occurrence(locals, vec![0, 8, 14], vec![], true),
                occurrence(f, vec![1, 4, 5], vec![1, 0, 3, 19], true),
                occurrence(locals, vec![2, 2, 8], vec![], false),
                occurrence("local 0", vec![2, 2, 8], vec![], true),
                occurrence("local 0", vec![3, 9, 15], vec![], false),
            ],
            symbols: vec![information(locals), information(f)],
        }];
        let (_, refs, _) = parse_index(dir.path(), documents, CPP_LANGUAGE);
        let edges: Vec<(&str, &str, &str)> = refs
            .iter()
            .map(|r| {
                (
                    r.caller_symbol.as_str(),
                    r.callee_symbol.as_str(),
                    r.callee_qualified.as_str(),
                )
            })
            .collect();
        assert_eq!(
            edges,
            // The local's identity is its definition position and name,
            // the same in every configuration (`local 0` is one run's).
            vec![("f", "LOCALS", locals), ("f", "n_embd", "local 2:2 n_embd")]
        );
    }

    /// scip-python 0.6.8 writes `posixpath/dirname().` for `os.path.isdir`
    /// and `os.path.join` after it has resolved `os.path.dirname` (the
    /// occurrences below are the ones it wrote for this file). Those rows
    /// would be false: left out and counted. An `as` alias keeps its row.
    #[test]
    fn a_scip_python_reference_to_the_wrong_symbol_is_left_out_and_counted() {
        use crate::scip_proto::Document;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("m.py"),
            "import os\nos.makedirs(os.path.dirname(\"a\"))\nif os.path.isdir(\"b\"):\n    p = os.path.join(\"c\", \"d\")\nfrom os.path import basename as base\nbase(\"e\")\n",
        )
        .unwrap();
        let m = "scip-python python p 0.1 m/__init__:";
        let dirname = "scip-python python python-stdlib 3.11 posixpath/dirname().";
        let basename = "scip-python python python-stdlib 3.11 posixpath/basename().";
        let documents = vec![Document {
            language: "python".into(),
            relative_path: "m.py".into(),
            occurrences: vec![
                occurrence(m, vec![0, 0, 0], vec![0, 0, 6, 0], true),
                occurrence(dirname, vec![1, 20, 27], vec![], false),
                occurrence(dirname, vec![2, 11, 16], vec![], false),
                occurrence(dirname, vec![3, 16, 20], vec![], false),
                occurrence(basename, vec![5, 0, 4], vec![], false),
            ],
            symbols: vec![information(m)],
        }];
        let (_, refs, omissions) = parse_index(dir.path(), documents, "python");
        let kept: Vec<(i32, &str)> = refs
            .iter()
            .map(|r| (r.line, r.callee_symbol.as_str()))
            .collect();
        assert_eq!(kept, vec![(1, "dirname"), (5, "basename")]);
        let wrong = omissions
            .0
            .get("scip-python-wrong-symbol")
            .copied()
            .unwrap_or_default();
        assert_eq!((wrong.symbols, wrong.refs), (0, 2));
    }

    /// A test file's text and, for each `needle`, the 0-based (line,
    /// start, end) of its first occurrence: the ranges an indexer writes.
    fn write_source(root: &Path, path: &str, text: &str) -> impl Fn(&str) -> Vec<i32> {
        std::fs::write(root.join(path), text).unwrap();
        let lines: Vec<String> = text.lines().map(String::from).collect();
        move |needle: &str| {
            // `needle` is `name` or `context|name`: the name inside the
            // first line holding the context.
            let (context, name) = needle.split_once('|').unwrap_or((needle, needle));
            let (line, text) = lines
                .iter()
                .enumerate()
                .find(|(_, l)| l.contains(context))
                .unwrap_or_else(|| panic!("{context} not in the fixture"));
            let col = text.find(context).unwrap() + context.find(name).unwrap();
            let (line, col) = (i32::try_from(line).unwrap(), i32::try_from(col).unwrap());
            vec![line, col, col + i32::try_from(name.len()).unwrap()]
        }
    }

    fn edges(refs: &[ScipRefRecord]) -> Vec<(i32, i32, String, String, String, String)> {
        let mut edges: Vec<_> = refs
            .iter()
            .map(|r| {
                (
                    r.line,
                    r.start_col,
                    r.caller_symbol.clone(),
                    r.callee_symbol.clone(),
                    r.callee_qualified.clone(),
                    r.ref_kind.clone(),
                )
            })
            .collect();
        edges.sort();
        edges
    }

    fn edge(
        at: &[i32],
        caller: &str,
        callee: &str,
        qualified: &str,
        kind: &str,
    ) -> (i32, i32, String, String, String, String) {
        (
            at[0],
            at[1],
            caller.into(),
            callee.into(),
            qualified.into(),
            kind.into(),
        )
    }

    /// Test B class 2. scip-clang writes a prototype in a header and an
    /// in-class declaration of an out-of-line method as references (as it
    /// wrote them for this header). Upstream dropped the first (no
    /// enclosing definition) and gave the second to whatever definition
    /// began in the 50 lines before it; the file and the class enclose them.
    #[test]
    fn a_header_declaration_is_a_reference_from_its_file_or_its_class() {
        use crate::scip_proto::Document;
        let dir = tempfile::tempdir().unwrap();
        let at = write_source(
            dir.path(),
            "shapes.h",
            "int area(int w, int h);\nstruct shape {\n    int twice() const;\n};\n",
        );
        let file = "cxx . . $ `<file>/shapes.h`/";
        let area = "cxx . . $ area(9b79fb6aee4c0440).";
        let shape = "cxx . . $ shape#";
        let twice = "cxx . . $ shape#twice(455f465bc33b4cdf).";
        let documents = vec![Document {
            language: "C++".into(),
            relative_path: "shapes.h".into(),
            occurrences: vec![
                occurrence(file, vec![0, 0, 1], vec![], true),
                occurrence(area, at("area"), vec![], false),
                occurrence("local 0", at("w"), vec![], true),
                occurrence(shape, at("shape"), vec![], true),
                occurrence(twice, at("twice"), vec![], false),
            ],
            symbols: vec![information(shape), information("local 0")],
        }];
        let (symbols, refs, omissions) = parse_index(dir.path(), documents, CPP_LANGUAGE);
        assert_eq!(
            edges(&refs),
            vec![
                edge(&at("area"), "shapes.h", "area", area, "direct"),
                edge(&at("twice"), "shape", "twice", twice, "direct"),
            ]
        );
        // The class's row spans its body; the file has none (no token names
        // it); nothing is left out for want of a caller.
        let class = symbols.iter().find(|s| s.name == "shape").unwrap();
        assert_eq!((class.line_start, class.line_end), (1, 3));
        assert!(!omissions.0.contains_key("no-enclosing-definition"));
    }

    /// Test B class 3. A call through a virtual method's declaration may run
    /// each override (scip-clang's `is_implementation`): a dynamic row per
    /// override beside the direct one; a call qualified by the class runs
    /// that method only. An implicit destructor (scip-clang defines it at
    /// its class's name) encloses nothing: upstream made it the caller of
    /// the 50 lines after the class's name.
    #[test]
    fn a_virtual_call_reaches_each_override_and_an_implicit_member_encloses_nothing() {
        use crate::scip_proto::{Document, Relationship};
        let dir = tempfile::tempdir().unwrap();
        let at = write_source(
            dir.path(),
            "square.h",
            concat!(
                "struct square : shape {\n",
                "    int size() const override {\n",
                "        return helper();\n",
                "    }\n",
                "};\n",
                "int use(shape & s) {\n",
                "    return s.size() + s.shape::size();\n",
                "}\n",
            ),
        );
        let square = "cxx . . $ square#";
        let destructor = "cxx . . $ square#`~square`(ced63f7c635d850d).";
        let base = "cxx . . $ shape#";
        let base_size = "cxx . . $ shape#size(455f465bc33b4cdf).";
        let size = "cxx . . $ square#size(455f465bc33b4cdf).";
        let helper = "cxx . . $ helper(b126dc7c1de90089).";
        let use_ = "cxx . . $ use(5d1fe2b1f1a5ba8d).";
        let mut overriding = information(size);
        overriding.relationships = vec![Relationship {
            symbol: base_size.into(),
            is_reference: true,
            is_implementation: true,
            ..Default::default()
        }];
        // A class to its base: the same relationship, and no dispatch.
        let mut derived = information(square);
        derived.relationships = vec![Relationship {
            symbol: base.into(),
            is_implementation: true,
            ..Default::default()
        }];
        let documents = vec![Document {
            language: "C++".into(),
            relative_path: "square.h".into(),
            occurrences: vec![
                occurrence(square, at("square"), vec![], true),
                occurrence(destructor, at("square"), vec![], true),
                occurrence(base, at("shape"), vec![], false),
                occurrence(size, at("size"), vec![], true),
                occurrence(helper, at("helper"), vec![], false),
                occurrence(use_, at("use"), vec![], true),
                occurrence(base, at("use(shape|shape"), vec![], false),
                occurrence(base_size, at("s.size|size"), vec![], false),
                occurrence(base_size, at("::size|size"), vec![], false),
            ],
            symbols: vec![
                derived,
                information(destructor),
                overriding,
                information(use_),
            ],
        }];
        let (_, refs, _) = parse_index(dir.path(), documents, CPP_LANGUAGE);
        assert_eq!(
            edges(&refs),
            vec![
                edge(&at("shape"), "square", "shape", base, "direct"),
                edge(&at("helper"), "size", "helper", helper, "direct"),
                edge(&at("use(shape|shape"), "use", "shape", base, "direct"),
                edge(&at("s.size|size"), "use", "size", base_size, "direct"),
                edge(&at("s.size|size"), "use", "size", size, "dynamic"),
                edge(&at("::size|size"), "use", "size", base_size, "direct"),
            ]
        );
    }

    /// Test B class 4. A call far into a long function (here 60 lines past
    /// its name), a call inside a lambda (scip-clang defines no scope for
    /// it), a recursive call and a call to another overload all belong to
    /// the function that holds them. Upstream's 50-line guess left the far
    /// ones with no caller.
    #[test]
    fn calls_anywhere_in_a_long_function_belong_to_it() {
        use crate::scip_proto::Document;
        let dir = tempfile::tempdir().unwrap();
        let mut text = String::from("static int pick(int a) { return a; }\n");
        text.push_str("static int pick(int a, int b) {\n");
        text.push_str("    auto twice = [&](int x) { return pick(x) * 2; };\n");
        for _ in 0..58 {
            text.push_str("    a = twice(a); // } {\n");
        }
        text.push_str("    return pick(a) + pick(b, a - 1);\n}\n");
        let at = write_source(dir.path(), "long.cpp", &text);
        let one = "cxx . . $ pick(7864480464b09eea).";
        let two = "cxx . . $ pick(9b79fb6aee4c0440).";
        let documents = vec![Document {
            language: "C++".into(),
            relative_path: "long.cpp".into(),
            occurrences: vec![
                occurrence(one, at("pick"), vec![], true),
                occurrence(two, at("int pick(int a, int b)|pick"), vec![], true),
                occurrence(one, at("return pick(x)|pick"), vec![], false),
                occurrence(one, at("return pick(a)|pick"), vec![], false),
                occurrence(two, at("pick(b|pick"), vec![], false),
            ],
            symbols: vec![information(one), information(two)],
        }];
        let (symbols, refs, omissions) = parse_index(dir.path(), documents, CPP_LANGUAGE);
        // Both are `static`: qualified by their file (class 1 of run 3).
        let (one, two) = (
            in_file_scope(one, "long.cpp"),
            in_file_scope(two, "long.cpp"),
        );
        assert_eq!(
            edges(&refs),
            vec![
                edge(&at("return pick(x)|pick"), "pick", "pick", &one, "direct"),
                edge(&at("return pick(a)|pick"), "pick", "pick", &one, "direct"),
                edge(&at("pick(b|pick"), "pick", "pick", &two, "direct"),
            ]
        );
        assert!(refs.iter().all(|r| r.caller_qualified == two));
        let spans: Vec<(i32, i32)> = symbols.iter().map(|s| (s.line_start, s.line_end)).collect();
        assert_eq!(spans, vec![(0, 0), (1, 62)]);
        assert!(omissions.is_empty());
    }

    /// Test B class 5. scip-python gives a method an enclosing range and its
    /// `self` parameter none (as it wrote them for this file). Upstream
    /// guessed 50 lines for the parameter, which then began after the method
    /// and so was the caller of every `self.method()` in it.
    #[test]
    fn a_call_through_self_belongs_to_the_method_not_its_parameter() {
        use crate::scip_proto::Document;
        let dir = tempfile::tempdir().unwrap();
        let at = write_source(
            dir.path(),
            "shapes.py",
            concat!(
                "class Base:\n",
                "    def size(self) -> int:\n",
                "        return 1\n",
                "\n",
                "    def twice(self) -> int:\n",
                "        return self.size() * 2\n",
            ),
        );
        let p = "scip-python python p 0.1 shapes/";
        let base = format!("{p}Base#");
        let size = format!("{p}Base#size().");
        let twice = format!("{p}Base#twice().");
        let this = format!("{p}Base#twice().(self)");
        let documents = vec![Document {
            language: "python".into(),
            relative_path: "shapes.py".into(),
            occurrences: vec![
                occurrence(&base, at("Base"), vec![0, 0, 5, 30], true),
                occurrence(&size, at("size"), vec![1, 4, 2, 16], true),
                occurrence(&twice, at("twice"), vec![4, 4, 5, 30], true),
                occurrence(&this, at("twice(self|self"), vec![], true),
                occurrence(&this, at("self.size|self"), vec![], false),
                occurrence(&size, at("self.size|size"), vec![], false),
            ],
            symbols: vec![
                information(&base),
                information(&size),
                information(&twice),
                information(&this),
            ],
        }];
        let (_, refs, _) = parse_index(dir.path(), documents, "python");
        let callers: Vec<(&str, &str)> = refs
            .iter()
            .map(|r| (r.caller_symbol.as_str(), r.callee_symbol.as_str()))
            .collect();
        assert_eq!(callers, vec![("twice", "(self)"), ("twice", "size")]);
    }

    #[test]
    fn format_export_report_empty() {
        let summary = ExportSummary::default();
        let report = format_export_report(&summary);
        assert!(report.contains("No languages detected"));
    }

    #[test]
    fn format_export_report_with_data() {
        let summary = ExportSummary {
            languages_exported: vec!["rust".into()],
            languages_skipped: vec![SkippedLanguage {
                language: "TypeScript".into(),
                reason: "scip-typescript not found in PATH".into(),
                install_hint: "npm install -g @sourcegraph/scip-typescript".into(),
            }],
            total_symbols: 847,
            total_refs: 1200,
        };
        let report = format_export_report(&summary);
        assert!(report.contains("rust"));
        assert!(report.contains("847 symbols"));
        assert!(report.contains("TypeScript"));
        assert!(report.contains("npm install"));
    }
}

#[cfg(test)]
mod change_set_gate_tests {
    use super::*;
    use std::collections::HashSet;

    fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    /// THE CASE THAT COST A MACHINE. On 2026-08-26 edits to python, shell,
    /// json and markdown armed a whole-workspace rust-analyzer export
    /// (~11 GiB) beside a 47 GiB judge daemon on a host with a ~55 GiB wall.
    /// None of those extensions belongs to any exporter but `.py`, and the
    /// gate must see that plainly.
    #[test]
    fn prose_and_shell_changes_reach_no_exporter() {
        for exts in [
            set(&["md"]),
            set(&["json"]),
            set(&["sh"]),
            set(&["toml"]),
            set(&["md", "json", "sh", "toml", "txt"]),
        ] {
            assert!(
                exporters_covering(&exts).is_empty(),
                "no exporter declares any of {exts:?}, so a full export learns nothing"
            );
        }
    }

    #[test]
    fn an_empty_change_set_reaches_no_exporter() {
        assert!(exporters_covering(&set(&[])).is_empty());
        // and the composed predicate short-circuits regardless of PATH
        assert!(!changed_extensions_have_exporter(&set(&[])));
        assert!(!changed_extensions_have_exporter(&set(&["md", "sh"])));
    }

    #[test]
    fn a_rust_change_reaches_the_rust_exporter() {
        let hit = exporters_covering(&set(&["rs"]));
        assert_eq!(hit.len(), 1, "exactly one exporter declares .rs");
        assert_eq!(hit[0].language_id, "rust");
        assert_eq!(hit[0].command, "rust-analyzer");
    }

    /// A mixed change set arms on the code in it, not on the prose beside it.
    #[test]
    fn a_mixed_change_set_arms_on_its_code() {
        let hit = exporters_covering(&set(&["md", "rs", "json"]));
        assert_eq!(hit.len(), 1);
        assert_eq!(hit[0].language_id, "rust");
    }

    /// Every extension an exporter declares must be matchable — a typo in a
    /// config (leading dot, uppercase) would silently stop arming that
    /// language forever, and the symptom is a graph that quietly goes stale.
    #[test]
    fn every_declared_extension_is_matchable() {
        for exporter in all_exporters() {
            for ext in exporter.extensions {
                assert!(
                    !ext.starts_with('.')
                        && ext
                            .chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()),
                    "{}: extension {ext:?} is not the bare lowercase form the \
                     reindexer produces with to_ascii_lowercase()",
                    exporter.language_id
                );
                assert!(
                    !exporters_covering(&set(&[ext])).is_empty(),
                    "{}: declares {ext:?} but nothing matches it",
                    exporter.language_id
                );
            }
        }
    }
}
