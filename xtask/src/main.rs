//! The campaign's gate and its first instruments: roles, names, notbuilt.
//! The laws, freeze, change, reds and plants come at S2; until then they
//! report never ran.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

mod embed_double;

const NAMES: &[&str] = &[
    "commonwealth",
    "deep_research",
    "deep-research",
    "eutropia",
    "euphemia",
    "ersilia",
    "zoracite",
    "sovereign",
    "corpus-engine",
    "understanding-vocab",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Passed,
    Failed,
    CouldNotJudge,
    NeverRan,
}

impl Verdict {
    fn as_str(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::CouldNotJudge => "could not judge",
            Self::NeverRan => "never ran",
        }
    }
}

fn main() -> ExitCode {
    let arg = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "gate".to_string());
    let code = match arg.as_str() {
        "gate" => gate(),
        "rewrite" => command(rewrite(
            std::env::args().nth(2).as_deref() == Some("--prepare"),
        )),
        "roles" => command(roles()),
        "names" => command(names()),
        "private" => command(private()),
        "bundle" => command(bundle()),
        "notbuilt" => {
            let tighten = std::env::args().nth(2).as_deref() == Some("--tighten");
            command(notbuilt(tighten))
        }
        "embed-double" => {
            let dim = match std::env::args().nth(2) {
                None => 1024,
                Some(d) => match d.parse() {
                    Ok(d) if d > 0 => d,
                    _ => {
                        eprintln!("usage: cargo xtask embed-double [DIM]");
                        return ExitCode::from(2);
                    }
                },
            };
            embed_double::run(dim)
        }
        "laws" | "freeze" | "change" | "reds" | "plants" => {
            println!("never ran: {arg} is not built (S2)");
            0
        }
        other => {
            eprintln!("unknown command: {other}");
            2
        }
    };
    ExitCode::from(code)
}

fn command(result: Result<(), String>) -> u8 {
    match result {
        Ok(()) => {
            println!("passed");
            0
        }
        Err(message) => {
            eprintln!("failed: {message}");
            1
        }
    }
}

fn gate() -> u8 {
    // L6 (docs/EUTROPIA_CAMPAIGN.md, 2026-10-23): the workspace holds the
    // live crates step one lifted and the campaign crates the queue moves
    // them into. Format and the whole workspace's tests judge both. Clippy,
    // roles, names and notbuilt judge the campaign crates (quality/ROLES.toml's
    // [crate] table): upstream's lints and names are upstream's, and a
    // campaign crate that depends on a live crate fails roles ("depends on
    // unknown crate"), so the boundary only tightens as the moves land.
    let frame = frame_crates().unwrap_or_default();
    let mut clippy = vec!["clippy".to_string()];
    for name in &frame {
        clippy.push("-p".into());
        clippy.push(name.clone());
    }
    clippy.extend(["--all-targets", "--", "-D", "warnings"].map(String::from));
    let clippy: Vec<&str> = clippy.iter().map(String::as_str).collect();
    let mut rows: Vec<(String, Verdict, String)> = vec![
        run_cargo(
            "fmt",
            &["fmt", "--all", "--check"],
            "cargo fmt --all --check",
        ),
        run_cargo(
            "clippy",
            &clippy,
            "cargo clippy -p <each campaign crate> --all-targets -- -D warnings",
        ),
        // Every test binary runs: without --no-fail-fast one failing binary hid every
        // test after it (EVIDENCE_BARS.md section 7; the operator took this act 2026-11-24).
        run_cargo(
            "test",
            &["test", "--workspace", "--no-fail-fast"],
            "cargo test --workspace --no-fail-fast",
        ),
        row("rewrite", rewrite(false)),
        row("roles", roles()),
        row("names", names()),
        row("private", private()),
        row("bundle", bundle()),
        row("notbuilt", notbuilt(false)),
        lean(),
    ];

    for name in ["laws", "freeze", "change", "reds", "plants"] {
        rows.push((
            name.to_string(),
            Verdict::NeverRan,
            "not built (S2)".to_string(),
        ));
    }

    match demo_rows() {
        Ok(mut demos) => rows.append(&mut demos),
        Err(message) => rows.push(("demo".to_string(), Verdict::Failed, message)),
    }

    print_rows(&rows);
    if rows
        .iter()
        .any(|(_, verdict, _)| matches!(verdict, Verdict::Failed | Verdict::CouldNotJudge))
    {
        println!("gate: failed");
        1
    } else {
        println!("gate: passed");
        0
    }
}

// The independent Cargo workspace is invisible to the root's --workspace.
// Workers run this same subset locally before the full land check.
fn rewrite(prepare: bool) -> Result<(), String> {
    for args in [
        &["fmt", "--all", "--check"][..],
        &[
            "clippy",
            "--locked",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
        &["test", "--locked", "--workspace", "--no-fail-fast"],
    ] {
        cargo_in("rewrite", args)?;
    }
    if prepare {
        // Match the gate's environment as well as its three dependency sets.
        // ring tracks the outer CARGO_MANIFEST_DIR and CARGO_PKG_* variables.
        cargo_in(".", &["test", "--workspace", "--locked", "--no-run"])?;
        cargo_in(".", &["build", "--locked", "-p", "ceek-enrich"])?;
        cargo_in(
            ".",
            &[
                "build",
                "--locked",
                "-p",
                "ceek-enrich",
                "-p",
                "ceek-serve",
                "-p",
                "xtask",
            ],
        )?;
    }
    Ok(())
}

fn cargo_in(dir: &str, args: &[&str]) -> Result<(), String> {
    let label = format!("{dir}/ cargo {}", args.join(" "));
    let status = Command::new("cargo")
        .current_dir(dir)
        .args(args)
        .status()
        .map_err(|err| format!("{label}: {err}"))?;
    if !status.success() {
        return Err(format!("{label}: {status}"));
    }
    Ok(())
}

fn row(name: &str, result: Result<(), String>) -> (String, Verdict, String) {
    match result {
        Ok(()) => (name.to_string(), Verdict::Passed, String::new()),
        Err(message) => (name.to_string(), Verdict::Failed, message),
    }
}

/// The lean row (docs/OPEN_LAYERS.md §7): build the fixture with the replay
/// embedder, measure the local and published footprint and served recall, and
/// hold `quality/lean.toml`. The harness owns the four verdicts; the row
/// renders its exit code. A missing fixture is never-ran, not a failure.
fn lean() -> (String, Verdict, String) {
    if !Path::new("quality/lean/fixture/recipe.toml").exists() {
        return (
            "lean".to_string(),
            Verdict::NeverRan,
            "the fixture is not built".to_string(),
        );
    }
    match Command::new("cargo")
        .args(["run", "-q", "-p", "ceek-enrich", "--", "lean-gate"])
        .status()
    {
        Ok(status) if status.success() => ("lean".to_string(), Verdict::Passed, String::new()),
        Ok(status) if status.code() == Some(3) => (
            "lean".to_string(),
            Verdict::CouldNotJudge,
            "the fixture could not be judged".to_string(),
        ),
        Ok(status) => (
            "lean".to_string(),
            Verdict::Failed,
            format!("ceek-enrich lean-gate exited {status}"),
        ),
        Err(error) => (
            "lean".to_string(),
            Verdict::CouldNotJudge,
            format!("ceek-enrich lean-gate: {error}"),
        ),
    }
}

fn run_cargo(name: &str, args: &[&str], detail: &str) -> (String, Verdict, String) {
    match Command::new("cargo").args(args).status() {
        Ok(status) if status.success() => (name.to_string(), Verdict::Passed, detail.to_string()),
        Ok(status) => (
            name.to_string(),
            Verdict::Failed,
            format!("{detail} exited {status}"),
        ),
        Err(error) => (
            name.to_string(),
            Verdict::Failed,
            format!("{detail}: {error}"),
        ),
    }
}

fn print_rows(rows: &[(String, Verdict, String)]) {
    for (name, verdict, detail) in rows {
        if detail.is_empty() {
            println!("{name:<10} {:<15}", verdict.as_str());
        } else {
            println!("{name:<10} {:<15} {detail}", verdict.as_str());
        }
    }
}

fn demo_rows() -> Result<Vec<(String, Verdict, String)>, String> {
    let mut rows = Vec::new();
    let entries = fs::read_dir("demo").map_err(|error| format!("read demo/: {error}"))?;
    for entry in entries {
        let path = entry
            .map_err(|error| format!("read demo/: {error}"))?
            .path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("sh") {
            continue;
        }
        let name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("demo")
            .to_string();
        let status = Command::new("sh")
            .arg(&path)
            .status()
            .map_err(|error| format!("run {}: {error}", path.display()))?;
        let row = match status.code() {
            Some(0) => (name, Verdict::Passed, String::new()),
            Some(3) => (
                name,
                Verdict::NeverRan,
                "the step has not landed".to_string(),
            ),
            Some(_) => (
                name,
                Verdict::Failed,
                format!("{} exited {status}", path.display()),
            ),
            None => (
                name,
                Verdict::CouldNotJudge,
                format!("{} was ended by a signal", path.display()),
            ),
        };
        rows.push(row);
    }
    Ok(rows)
}

fn roles() -> Result<(), String> {
    let roles_text = fs::read_to_string("quality/ROLES.toml")
        .map_err(|error| format!("read quality/ROLES.toml: {error}"))?;
    let roles_doc: toml::Value = toml::from_str(&roles_text)
        .map_err(|error| format!("parse quality/ROLES.toml: {error}"))?;
    let roles = roles_doc
        .get("role")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| "quality/ROLES.toml has no [role] table".to_string())?;
    let crates = roles_doc
        .get("crate")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| "quality/ROLES.toml has no [crate] table".to_string())?;
    let backstage: BTreeSet<&str> = roles_doc
        .get("backstage")
        .and_then(toml::Value::as_array)
        .map(|entries| entries.iter().filter_map(toml::Value::as_str).collect())
        .unwrap_or_default();
    let workspace_text =
        fs::read_to_string("Cargo.toml").map_err(|error| format!("read Cargo.toml: {error}"))?;
    let workspace_doc: toml::Value =
        toml::from_str(&workspace_text).map_err(|error| format!("parse Cargo.toml: {error}"))?;
    let workspace_dependencies = workspace_doc
        .get("workspace")
        .and_then(|workspace| workspace.get("dependencies"))
        .and_then(toml::Value::as_table)
        .cloned()
        .unwrap_or_default();

    for (name, entry) in crates {
        if backstage.contains(name.as_str()) {
            continue;
        }
        let role = entry
            .get("role")
            .and_then(toml::Value::as_str)
            .ok_or_else(|| format!("[crate.{name}] has no role"))?;
        let allowed: BTreeSet<&str> = roles
            .get(role)
            .and_then(|role| role.get("may_depend_on"))
            .and_then(toml::Value::as_array)
            .map(|entries| entries.iter().filter_map(toml::Value::as_str).collect())
            .ok_or_else(|| format!("[role.{role}] has no may_depend_on"))?;
        let uses: BTreeSet<&str> = entry
            .get("uses")
            .and_then(toml::Value::as_array)
            .map(|entries| entries.iter().filter_map(toml::Value::as_str).collect())
            .unwrap_or_default();

        let manifest_path = Path::new("crates").join(name).join("Cargo.toml");
        let manifest_text = fs::read_to_string(&manifest_path)
            .map_err(|error| format!("read {}: {error}", manifest_path.display()))?;
        let manifest: toml::Value = toml::from_str(&manifest_text)
            .map_err(|error| format!("parse {}: {error}", manifest_path.display()))?;
        // A test or a build script links its dependencies too: reading only
        // [dependencies] let a dev-dependency on the other system's store
        // pass unseen (the plant, cec-s1-1-dr-loop: `corpus-index = {
        // workspace = true }` under dr-core's [dev-dependencies] passed).
        let mut dependencies = toml::map::Map::new();
        for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
            if let Some(entries) = manifest.get(table).and_then(toml::Value::as_table) {
                dependencies.extend(entries.clone());
            }
        }

        for (dependency, value) in &dependencies {
            // A path dep is spelled two ways: `path = ...` in the member, or
            // `{ workspace = true }` naming a root [workspace.dependencies]
            // entry that carries the path. Reading only the first let a
            // workspace-inherited edge pass unseen (the plant, cec-s1-1-dr-
            // loop: `host-kit = { workspace = true }` in dr-core passed).
            if !is_path_dependency(dependency, value, &workspace_dependencies) {
                continue;
            }
            let dependency_role = crates
                .get(dependency)
                .and_then(|entry| entry.get("role"))
                .and_then(toml::Value::as_str)
                .ok_or_else(|| format!("{name} depends on unknown crate {dependency}"))?;
            if !allowed.contains(dependency_role) {
                return Err(format!(
                    "{name} ({role}) depends on {dependency} ({dependency_role}), not allowed"
                ));
            }
            if !uses.contains(dependency.as_str()) {
                return Err(format!(
                    "{name} depends on {dependency} but does not list it in uses"
                ));
            }
        }
        for used in &uses {
            if !dependencies.contains_key(*used) {
                return Err(format!(
                    "{name} lists {used} in uses but does not depend on it"
                ));
            }
        }
    }
    Ok(())
}

/// Whether a member's dependency entry resolves to a path crate, directly or
/// through the root's `[workspace.dependencies]`.
fn is_path_dependency(
    dependency: &str,
    value: &toml::Value,
    workspace_dependencies: &toml::map::Map<String, toml::Value>,
) -> bool {
    if value.get("path").and_then(toml::Value::as_str).is_some() {
        return true;
    }
    value.get("workspace").and_then(toml::Value::as_bool) == Some(true)
        && workspace_dependencies
            .get(dependency)
            .and_then(|entry| entry.get("path"))
            .and_then(toml::Value::as_str)
            .is_some()
}

fn names() -> Result<(), String> {
    // The names gate holds the naming boundary of the campaign's own code:
    // the frame crates in quality/ROLES.toml. The other crates under
    // crates/ are the lift queue's as-found copies of the upstream live
    // slice — their names are upstream's, held by the port gate
    // (scripts/ports.py + the `ported from` provenance rule), not by this
    // one. A file a port row landed into a frame crate is likewise
    // upstream's (a fork does not rename); a line of the mandated
    // provenance is exempt wherever it sits. New seam code has no such
    // cover: naming another system in it fails here.
    let frame = frame_crates()?;
    let ported = port_destinations()?;
    for name in &frame {
        let mut files = Vec::new();
        let root = Path::new("crates").join(name);
        walk(&root, &mut files)?;
        for file in files {
            // Like-for-like: port_destinations() canonicalizes (absolute),
            // so a relative walk entry never matched and a port row's file
            // was never actually skipped (first hit: dr-wire's landed wire
            // record, cec-s1-1-dr-loop).
            let file = file
                .canonicalize()
                .map_err(|error| format!("resolve {}: {error}", file.display()))?;
            if ported.contains(&file) {
                continue;
            }
            let text = fs::read_to_string(&file)
                .map_err(|error| format!("read {}: {error}", file.display()))?;
            for (number, line) in text.lines().enumerate() {
                if line.contains(PORTED_FROM) {
                    continue;
                }
                let lower = line.to_lowercase();
                for name in NAMES {
                    if lower.contains(name) {
                        return Err(format!(
                            "{}:{}: prohibited name {name}",
                            file.display(),
                            number + 1
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

/// The repository is public: no tracked file may name the home folder of
/// whoever runs the gate ($HOME), or carry a line of the clone's
/// `private-patterns` file in its git directory (`.git/info/private-patterns`,
/// one fixed string a line, `#` a comment). That file stays out of the tree,
/// so a maintainer can list a personal address without publishing it.
fn private() -> Result<(), String> {
    let mut patterns = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        let home = home.trim_end_matches('/');
        if home.len() > 1 {
            patterns.push(format!("{home}/"));
        }
    }
    let common = Command::new("git")
        .args(["rev-parse", "--git-common-dir"])
        .output()
        .map_err(|error| format!("run git rev-parse: {error}"))?;
    if !common.status.success() {
        return Err("not in a git checkout: git rev-parse --git-common-dir failed".into());
    }
    let common = String::from_utf8_lossy(&common.stdout).trim().to_string();
    let local = Path::new(&common).join("info").join("private-patterns");
    if let Ok(text) = fs::read_to_string(&local) {
        patterns.extend(
            text.lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
                .map(String::from),
        );
    }
    if patterns.is_empty() {
        return Ok(());
    }
    let mut grep = Command::new("git");
    grep.args(["grep", "-l", "-I", "-F"]);
    for pattern in &patterns {
        grep.arg("-e").arg(pattern);
    }
    let output = grep
        .output()
        .map_err(|error| format!("run git grep: {error}"))?;
    match output.status.code() {
        Some(1) => Ok(()),
        Some(0) => {
            let files = String::from_utf8_lossy(&output.stdout);
            let files: Vec<&str> = files.lines().collect();
            Err(format!(
                "tracked files carry a home path or a private pattern: {}",
                files.join(", ")
            ))
        }
        _ => Err(format!(
            "git grep: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )),
    }
}

/// The release binary bundles two systems without joining them (operator,
/// 2026-12-16): the evidence engine (`ceek-enrich`) never depends, however
/// indirectly, on the deep-research system (`sovereign-core`, `dr-*`), the
/// deep-research crates never depend on the engine. `ceek`, the packaging
/// crate that links both, has no library, so cargo lets nothing depend on it
/// (a dependency on it is dropped, which a plant showed). Read from `cargo
/// metadata`'s resolved graph, normal dependencies only.
fn bundle() -> Result<(), String> {
    const ENGINE: &str = "ceek-enrich";
    let research = |name: &str| name == "sovereign-core" || name.starts_with("dr-");
    let out = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--locked"])
        .output()
        .map_err(|error| format!("run cargo metadata: {error}"))?;
    if !out.status.success() {
        return Err(format!(
            "cargo metadata: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|error| format!("parse cargo metadata: {error}"))?;
    // Package id -> name, for the workspace's own packages.
    let members: BTreeSet<&str> = meta["workspace_members"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str())
        .collect();
    let names: BTreeMap<&str, &str> = meta["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| Some((p["id"].as_str()?, p["name"].as_str()?)))
        .collect();
    // Each node's normal dependencies (a dep whose kinds include a normal one).
    let mut edges: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for node in meta["resolve"]["nodes"].as_array().into_iter().flatten() {
        let Some(id) = node["id"].as_str() else {
            continue;
        };
        let deps = node["deps"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|d| {
                d["dep_kinds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|k| k["kind"].is_null())
            })
            .filter_map(|d| d["pkg"].as_str())
            .collect();
        edges.insert(id, deps);
    }
    let name = |id: &str| names.get(id).copied().unwrap_or(id).to_string();
    let reach = |from: &str| -> BTreeSet<String> {
        let mut seen = BTreeSet::new();
        let mut stack = vec![from];
        while let Some(id) = stack.pop() {
            for &dep in edges.get(id).map(Vec::as_slice).unwrap_or(&[]) {
                if seen.insert(name(dep)) {
                    stack.push(dep);
                }
            }
        }
        seen
    };
    let mut faults = Vec::new();
    let mut found_engine = false;
    for &id in &members {
        let pkg = name(id);
        let deps = reach(id);
        if pkg == ENGINE {
            found_engine = true;
            for dep in deps.iter().filter(|d| research(d)) {
                faults.push(format!("{ENGINE} depends on {dep}"));
            }
        }
        if research(&pkg) && deps.contains(ENGINE) {
            faults.push(format!("{pkg} depends on {ENGINE}"));
        }
    }
    if !found_engine {
        return Err(format!("no workspace package named {ENGINE}"));
    }
    if faults.is_empty() {
        Ok(())
    } else {
        Err(faults.join("; "))
    }
}

/// The mandated provenance prefix of a lifted file's header line (and of a
/// compile-fail fixture's trailing one).
const PORTED_FROM: &str = "ported from commonwealth-ai";

/// The frame crates: quality/ROLES.toml's [crate] table.
fn frame_crates() -> Result<Vec<String>, String> {
    let roles_text = fs::read_to_string("quality/ROLES.toml")
        .map_err(|error| format!("read quality/ROLES.toml: {error}"))?;
    let roles_doc: toml::Value = toml::from_str(&roles_text)
        .map_err(|error| format!("parse quality/ROLES.toml: {error}"))?;
    let crates = roles_doc
        .get("crate")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| "quality/ROLES.toml has no [crate] table".to_string())?;
    Ok(crates.keys().cloned().collect())
}

/// scripts/ports.py's destination paths, as canonicalized existing files.
/// The file is the port ledger of record; a missing ledger means nothing
/// has landed, so an empty set — the port gate (a later row) owns that
/// refusal, not the names gate.
fn port_destinations() -> Result<BTreeSet<PathBuf>, String> {
    let Ok(text) = fs::read_to_string("scripts/ports.py") else {
        return Ok(BTreeSet::new());
    };
    let mut destinations = BTreeSet::new();
    let mut rest = text.as_str();
    while let Some(start) = rest.find('"') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('"') else {
            break;
        };
        let literal = &after[..end];
        if let Ok(path) = Path::new(literal).canonicalize()
            && literal.starts_with("crates/")
        {
            destinations.insert(path);
        }
        rest = &after[end + 1..];
    }
    Ok(destinations)
}

fn walk(directory: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(directory)
        .map_err(|error| format!("read {}: {error}", directory.display()))?;
    for entry in entries {
        let path = entry
            .map_err(|error| format!("read {}: {error}", directory.display()))?
            .path();
        if path.is_dir() {
            walk(&path, files)?;
        } else if matches!(
            path.extension().and_then(|extension| extension.to_str()),
            Some("rs" | "toml" | "md")
        ) {
            files.push(path);
        }
    }
    Ok(())
}

fn notbuilt(tighten: bool) -> Result<(), String> {
    let counts = scan_notbuilt()?;
    if tighten {
        let mut text = String::from(
            "# The notbuilt ratchet: `NotBuilt::new(Layer::…)` call sites per layer.\n\
             # Lowered by `cargo xtask notbuilt --tighten`; raised only by hand.\n\n\
             [layers]\n",
        );
        for (layer, count) in &counts {
            text.push_str(&format!("{layer} = {count}\n"));
        }
        fs::write("quality/notbuilt.toml", text)
            .map_err(|error| format!("write quality/notbuilt.toml: {error}"))?;
        return Ok(());
    }
    let baseline_text = fs::read_to_string("quality/notbuilt.toml")
        .map_err(|error| format!("read quality/notbuilt.toml: {error}"))?;
    let baseline: toml::Value = toml::from_str(&baseline_text)
        .map_err(|error| format!("parse quality/notbuilt.toml: {error}"))?;
    let baseline = baseline
        .get("layers")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| "quality/notbuilt.toml has no [layers] table".to_string())?;
    for (layer, count) in &counts {
        let allowed = baseline
            .get(layer)
            .and_then(toml::Value::as_integer)
            .ok_or_else(|| format!("quality/notbuilt.toml has no layer {layer}"))?;
        if i64::try_from(*count).unwrap_or(i64::MAX) > allowed {
            return Err(format!(
                "layer {layer}: {count} NotBuilt call sites, baseline {allowed}"
            ));
        }
    }
    Ok(())
}

fn scan_notbuilt() -> Result<BTreeMap<String, usize>, String> {
    let mut files = Vec::new();
    walk(Path::new("crates"), &mut files)?;
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for file in files {
        if file.extension().and_then(|extension| extension.to_str()) != Some("rs") {
            continue;
        }
        let text = fs::read_to_string(&file)
            .map_err(|error| format!("read {}: {error}", file.display()))?;
        for line in text.lines() {
            let Some(rest) = line.split("NotBuilt::new(Layer::").nth(1) else {
                continue;
            };
            let layer = rest
                .split(|character: char| !character.is_alphanumeric() && character != '_')
                .next()
                .unwrap_or("");
            if !layer.is_empty() {
                *counts.entry(layer.to_string()).or_default() += 1;
            }
        }
    }
    Ok(counts)
}
