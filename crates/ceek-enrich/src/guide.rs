// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek-enrich guide`, and what the program prints run with no verb: where
//! this machine stands on the way to a first answer, step by step, and the
//! next command. Each step is done, next, waiting on an earlier one, or
//! optional, in words a person can follow and an agent can run; `--json`
//! gives the same as data. It only looks: it writes nothing and starts
//! nothing, and a model server it cannot reach is named, never replaced.

use std::time::Duration;

use serde_json::{Value, json};
use sovereign_enrichment_catalog::paths;

use crate::full_install::{Access, ModelsView, models_view_for_guide};

/// The sample record every build ships: twenty short documents about one
/// coin hoard, and the question its README asks.
const SAMPLE: &str = "wessex-hoard-doc";
const SAMPLE_QUESTION: &str = "Which coins are made of gold?";
const RECIPES_DOC: &str = "https://github.com/alexsbryan/ceek/blob/main/docs/RECIPES.md";
const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
/// Records named in the text before the rest are counted.
const LISTED: usize = 8;

/// The development binary's name, which the step texts are written with.
const DEV_PROGRAM: &str = "ceek-enrich";

/// The name this program was started as (`ceek`, `ceek-enrich`), for the
/// commands the guide prints.
pub(crate) fn program_name() -> String {
    std::env::args_os()
        .next()
        .and_then(|a| {
            std::path::Path::new(&a)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEV_PROGRAM.to_string())
}

/// `text` with its commands spelt as this program was started, and the name
/// this program was started as: for the help, which is written once, with the
/// development binary's name (`ceek --help` under v0.1.0 began "usage:
/// ceek-enrich <verb>" and named `ceek-enrich` in every line a reader would
/// copy).
pub(crate) fn for_this_program(text: &str) -> (String, String) {
    let program = program_name();
    let text = if program == DEV_PROGRAM {
        text.to_string()
    } else {
        respell(text, &program)
    };
    (text, program)
}

/// Every step's lines and commands, with the development binary's name
/// respelt as the program actually running.
fn spell_program(steps: &mut [Step], program: &str) {
    if program == DEV_PROGRAM {
        return;
    }
    for step in steps {
        for s in step.lines.iter_mut().chain(step.commands.iter_mut()) {
            *s = respell(s, program);
        }
    }
}

/// `s` with the development binary's name respelt as `program` wherever it
/// stands as a command: opened by the start of the text, a space, a backtick
/// or a bracket, and closed by a space, a backtick or the end. The name inside
/// a file path is left alone: the models file is `ceek-enrich/models.toml`
/// under every binary (`full_install::models_path`), and a guide that respelt
/// it told the release's reader to write a file the program never opens.
fn respell(s: &str, program: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    for (at, _) in s.match_indices(DEV_PROGRAM) {
        let end = at + DEV_PROGRAM.len();
        let opens = s[..at]
            .chars()
            .next_back()
            .is_none_or(|c| matches!(c, ' ' | '`' | '('));
        let closes = s[end..]
            .chars()
            .next()
            .is_none_or(|c| matches!(c, ' ' | '`'));
        out.push_str(&s[last..at]);
        out.push_str(if opens && closes {
            program
        } else {
            DEV_PROGRAM
        });
        last = end;
    }
    out.push_str(&s[last..]);
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Done,
    Next,
    Waiting,
    Optional,
}

impl Status {
    fn word(self) -> &'static str {
        match self {
            Status::Done => "done",
            Status::Next => "next",
            Status::Waiting => "waiting",
            Status::Optional => "optional",
        }
    }
}

struct Step {
    id: &'static str,
    title: &'static str,
    status: Status,
    lines: Vec<String>,
    commands: Vec<String>,
}

/// One model section as found: written in the file, and its server's answer.
struct Probe {
    section: &'static str,
    role: &'static str,
    model: Option<String>,
    base_url: Option<String>,
    /// `Some(Ok(ids))`: the server answered `/v1/models` with these ids.
    reached: Option<Result<Vec<String>, String>>,
    /// The section's key and consent, for a server off this machine.
    /// `None` for `[research]`, whose model is on this machine or refused.
    access: Option<Access>,
}

impl Probe {
    /// The server answers, and nothing in the models file keeps ceek from
    /// sending it text: a step is not done on a server an install would
    /// refuse.
    fn ready(&self) -> bool {
        self.model.is_some() && matches!(self.reached, Some(Ok(_))) && self.blocked().is_none()
    }

    /// Why this section's server would be sent nothing, if it would.
    fn blocked(&self) -> Option<String> {
        self.access.as_ref().and_then(|a| a.blocked(self.section))
    }

    /// The reachability line, then for a server off this machine what is
    /// released to it, or what keeps ceek from using it.
    fn line(&self) -> String {
        let mut line = self.reach_line();
        if self.model.is_none() || self.base_url.is_none() {
            return line;
        }
        if let Some(why) = self.blocked() {
            line.push_str(&format!("; but {why}"));
        } else if let Some(Access {
            on_box: false,
            consent: Some(class),
            ..
        }) = &self.access
        {
            line.push_str(&format!(
                "; a server off this machine, sent text up to `{class}` custody (its `consent` line)"
            ));
        }
        line
    }

    fn reach_line(&self) -> String {
        let (Some(model), Some(base)) = (&self.model, &self.base_url) else {
            return format!(
                "[{}] ({}): not set; it needs `model` and `base_url`",
                self.section, self.role
            );
        };
        match &self.reached {
            Some(Ok(ids)) if ids.iter().any(|id| id == model) => {
                format!(
                    "[{}] ({}): {model} at {base}, answering",
                    self.section, self.role
                )
            }
            Some(Ok(ids)) => format!(
                "[{}] ({}): {base} answers, but does not list `{model}` (it lists: {}); \
                 the name must be the one the server serves",
                self.section,
                self.role,
                listed(ids)
            ),
            Some(Err(why)) => format!(
                "[{}] ({}): {model} at {base}, not reachable: {why}",
                self.section, self.role
            ),
            None => format!("[{}] ({}): not checked", self.section, self.role),
        }
    }
}

/// The ids a server lists, for a line of the guide: the first few and how
/// many more, since a hosted service lists hundreds.
fn listed(ids: &[String]) -> String {
    const SHOWN: usize = 8;
    match ids.len() {
        0 => "nothing".to_string(),
        n if n <= SHOWN => ids.join(", "),
        n => format!("{}, and {} more", ids[..SHOWN].join(", "), n - SHOWN),
    }
}

pub async fn run(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut models_flag: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match (args[i].as_str(), args.get(i + 1)) {
            ("--json", _) => json_out = true,
            ("--models", Some(v)) => {
                models_flag = Some(v.clone());
                i += 1;
            }
            _ => {
                eprintln!("usage: ceek-enrich guide [--json] [--models <file>]");
                return 2;
            }
        }
        i += 1;
    }
    let view = match models_view_for_guide(models_flag.as_deref()) {
        Ok(v) => v,
        Err(e) => {
            // A file that does not read is itself the first step's finding.
            eprintln!("error: {e}");
            ModelsView::default()
        }
    };
    let probes = probe_all(&view).await;
    // Servers answering on this machine (detect.rs): asked only when the
    // file is missing or leaves [embed], [reader] or [query] unset.
    let local = crate::detect::look(&view).await;
    let records = installed_records();
    let mut steps = steps_with_local(&view, &probes, &records, &local);
    // Every command is spelt with the program actually running: `ceek` in
    // the release (crates/ceek), `ceek-enrich` in a development build.
    let program = program_name();
    spell_program(&mut steps, &program);
    // -- First look with no model (first_look.rs), 1 of 2: begin. With no
    // models file, the sample that ships already read is offered before the
    // steps, in two commands that need no model; `None` otherwise. --
    let mut first = crate::first_look::look(&view, &records);
    for s in first.iter_mut().flat_map(|f| f.texts_mut()) {
        *s = respell(s, &program);
    }
    // -- First look with no model, 1 of 2: end --
    if json_out {
        let out = json!({
            "program": program,
            "version": env!("CARGO_PKG_VERSION"),
            "data_root": paths::data_root().display().to_string(),
            "models_file": view.path.as_ref().map(|p| p.display().to_string()),
            "models_file_exists": view.exists,
            "local_servers": local.json(),
            "first_look": first.as_ref().map(crate::first_look::FirstLook::json),
            "records": records.iter().map(|(id, graph)| json!({"id": id, "graph": graph})).collect::<Vec<_>>(),
            "steps": steps.iter().map(|s| json!({
                "id": s.id,
                "title": s.title,
                "status": s.status.word(),
                "detail": s.lines,
                "commands": s.commands,
            })).collect::<Vec<Value>>(),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&out).unwrap_or_else(|_| out.to_string())
        );
    } else {
        print!("{}", text(first.as_ref(), &steps));
    }
    0
}

async fn probe_all(view: &ModelsView) -> Vec<Probe> {
    let client = reqwest::Client::builder()
        .timeout(PROBE_TIMEOUT)
        .build()
        .ok();
    let mut out = Vec::new();
    let research = (view.research.0.clone(), view.research.1.clone());
    let [embed, reader, query] = &view.access;
    for (section, role, (model, base), access) in [
        (
            "embed",
            "turns text into vectors for search",
            &view.embed,
            Some(embed),
        ),
        (
            "reader",
            "reads each document into claims",
            &view.reader,
            Some(reader),
        ),
        (
            "query",
            "turns a question into a query",
            &view.query,
            Some(query),
        ),
        (
            "research",
            "works an open question through deep research",
            &research,
            None,
        ),
    ] {
        // A hosted service lists its models only to a caller with its key.
        let key = access
            .and_then(|a| a.key_var.as_ref())
            .and_then(|(var, _)| std::env::var(var).ok())
            .filter(|k| !k.trim().is_empty());
        let key = key.as_deref().map(str::trim);
        let reached = match (&client, base) {
            (Some(c), Some(b)) if model.is_some() => {
                let mut ids = list_models(c, b, "models", key).await;
                // A service may list its embedding models apart from its
                // chat models (OpenRouter does, at /v1/embeddings/models):
                // ask there before saying the embed model is not listed.
                if let (Ok(found), "embed", Some(m)) = (&mut ids, section, model) {
                    if !found.contains(m) {
                        if let Ok(more) = list_models(c, b, "embeddings/models", key).await {
                            found.extend(more);
                        }
                    }
                }
                Some(ids)
            }
            _ => None,
        };
        out.push(Probe {
            section,
            role,
            model: model.clone(),
            base_url: base.clone(),
            reached,
            access: access.cloned(),
        });
    }
    out
}

/// The ids a server lists at `/v1/<route>` (`models`), for a `base_url`
/// written with or without its `/v1`.
async fn list_models(
    client: &reqwest::Client,
    base: &str,
    route: &str,
    key: Option<&str>,
) -> Result<Vec<String>, String> {
    let base = base.trim_end_matches('/');
    let url = if base.ends_with("/v1") {
        format!("{base}/{route}")
    } else {
        format!("{base}/v1/{route}")
    };
    let request = match key {
        Some(k) => client.get(&url).bearer_auth(k),
        None => client.get(&url),
    };
    let resp = request.send().await.map_err(|e| {
        if e.is_timeout() {
            format!("no answer from {url} in {}s", PROBE_TIMEOUT.as_secs())
        } else if e.is_connect() {
            format!("nothing is listening at {url}")
        } else {
            format!("{url}: {e}")
        }
    })?;
    if !resp.status().is_success() {
        return Err(format!("{url} answered {}", resp.status()));
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("{url} did not answer JSON: {e}"))?;
    Ok(body["data"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| m["id"].as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default())
}

/// The installed records, each with whether it holds a graph (what `ask`
/// and the door answer from).
fn installed_records() -> Vec<(String, bool)> {
    let indexes = paths::indexes_dir();
    let mut out: Vec<(String, bool)> = std::fs::read_dir(&indexes)
        .map(|d| {
            d.flatten()
                .filter(|e| e.path().is_dir())
                .map(|e| {
                    let atlas = e.path().join("atlas");
                    let graph =
                        atlas.join("ontology.json").is_file() && atlas.join("atoms.json").is_file();
                    (e.file_name().to_string_lossy().into_owned(), graph)
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// The steps with no look for servers on this machine, as the tests of the
/// steps themselves are written.
#[cfg(test)]
fn steps(view: &ModelsView, probes: &[Probe], records: &[(String, bool)]) -> Vec<Step> {
    steps_with_local(view, probes, records, &crate::detect::Local::default())
}

fn steps_with_local(
    view: &ModelsView,
    probes: &[Probe],
    records: &[(String, bool)],
    local: &crate::detect::Local,
) -> Vec<Step> {
    let file = view.path.as_ref().map_or_else(
        || "a models file (--models <file>)".to_string(),
        |p| p.display().to_string(),
    );
    let by = |s: &str| probes.iter().find(|p| p.section == s);
    let install_ready =
        by("embed").is_some_and(Probe::ready) && by("reader").is_some_and(Probe::ready);
    let query_ready = by("query").is_some_and(Probe::ready);

    // 1. Models.
    let mut lines = vec![
        "ceek reads and answers with models you run or name: any server that speaks the OpenAI API \
         (llama.cpp's llama-server, LM Studio, vLLM, or a hosted service, in which case your documents \
         and questions go to it). ceek never picks one for you."
            .to_string(),
    ];
    if view.exists {
        lines.push(format!("The models file is {file}:"));
        lines.extend(probes.iter().map(|p| format!("  {}", p.line())));
    // -- Servers on this machine (detect.rs), 1 of 2: begin. With one
    // answering, the example is the one `local.lines()` writes below, with
    // that server's URL; the placeholder example is for when none does. --
    } else if local.any_found() {
        lines.push(format!(
            "There is no models file yet. Write {file} with the models you use."
        ));
    // -- Servers on this machine, 1 of 2: end --
    } else {
        lines.push(format!(
            "There is no models file yet. Write {file} with the models you use, for example:"
        ));
        lines.extend(
            [
                "  [embed]     # turns text into vectors for search",
                "  model = \"<your embedding model>\"",
                "  base_url = \"http://127.0.0.1:8081\"",
                "",
                "  [reader]    # reads each document into claims (install)",
                "  model = \"<your chat model>\"",
                "  base_url = \"http://127.0.0.1:8080\"",
                "",
                "  [query]     # turns a question into a query (ask)",
                "  model = \"<your chat model>\"",
                "  base_url = \"http://127.0.0.1:8080\"",
            ]
            .map(String::from),
        );
        lines.push("Each `model` is the name the server lists at /v1/models.".to_string());
    }
    // -- Servers on this machine (detect.rs), 2 of 2: begin. What answered
    // at the usual local ports, or that nothing did; no lines when the file
    // sets every section, since then nothing was asked. --
    lines.extend(local.lines());
    // -- Servers on this machine, 2 of 2: end --
    // The hosted alternative, last, whether or not a server answered here:
    // someone with a server on this machine may still want a hosted reader.
    if !view.exists {
        lines.push(
            "A hosted service works the same way, with two more lines under each section that \
             names it, for example:"
                .to_string(),
        );
        lines.extend(
            [
                "  [reader]",
                "  model = \"<a model the service lists>\"",
                "  base_url = \"https://openrouter.ai/api\"",
                "  api_key_env = \"OPENROUTER_API_KEY\"   # the variable holding your key; the key is never written here",
                "  consent = \"personal\"                 # lets your documents' text go to that service; without it ceek sends it nothing",
            ]
            .map(String::from),
        );
    }
    let models_status = if install_ready && query_ready {
        Status::Done
    } else {
        Status::Next
    };
    let mut out = vec![Step {
        id: "models",
        title: "Models",
        status: models_status,
        lines,
        commands: if models_status == Status::Done {
            vec![]
        } else {
            vec!["ceek-enrich guide".to_string()]
        },
    }];

    // 2. A record.
    let graphs: Vec<&String> = records
        .iter()
        .filter(|(_, g)| *g)
        .map(|(id, _)| id)
        .collect();
    let mut lines = Vec::new();
    if !records.is_empty() {
        // Named up to a screenful; `--json` lists every one.
        let shown: Vec<&str> = graphs.iter().take(LISTED).map(|g| g.as_str()).collect();
        let more = graphs.len() - shown.len();
        let without = records.len() - graphs.len();
        let mut said = format!(
            "{} record(s) installed under {}",
            records.len(),
            paths::indexes_dir().display()
        );
        if !shown.is_empty() {
            said.push_str(&format!("; with a graph: {}", shown.join(", ")));
            if more > 0 {
                said.push_str(&format!(" and {more} more"));
            }
        }
        if without > 0 {
            said.push_str(&format!(
                "; {without} without a graph yet (`ceek-enrich guide --json` lists them all)"
            ));
        }
        lines.push(said);
    }
    let status = if !graphs.is_empty() {
        Status::Done
    } else if install_ready {
        Status::Next
    } else {
        Status::Waiting
    };
    if graphs.is_empty() {
        lines.push(format!(
            "Install the sample, twenty short documents about one coin hoard: the reader reads each \
             one into claims pinned to their words (minutes with a mid-size model; run it again and \
             it picks up where it stopped). For a folder of your own files, `ceek-enrich add \
             <folder>` writes the recipe; any other source needs one written by hand, a short \
             TOML file that says where the documents are: {RECIPES_DOC}."
        ));
        if status == Status::Waiting {
            lines.push("This waits on step 1: [embed] and [reader] must answer.".to_string());
        }
    }
    out.push(Step {
        id: "record",
        title: "A record",
        status,
        lines,
        commands: if graphs.is_empty() {
            vec![
                format!("ceek-enrich install {SAMPLE}"),
                "ceek-enrich install <your-recipe.toml>".to_string(),
            ]
        } else {
            vec![]
        },
    });

    // 3. Ask.
    let target = if graphs.is_empty() || graphs.iter().any(|g| *g == SAMPLE) {
        SAMPLE.to_string()
    } else {
        graphs[0].to_string()
    };
    let question = if target == SAMPLE {
        SAMPLE_QUESTION
    } else {
        "<your question>"
    };
    let ask_status = if graphs.is_empty() || !query_ready {
        Status::Waiting
    } else {
        Status::Next
    };
    let mut lines = vec![
        "Ask a record a question. The answer comes from its graph, not from a model's memory: \
         each row with the words it rests on and a citation token, what was searched, and the \
         query that was run. `--json` gives the same as data, for scripts and agents."
            .to_string(),
    ];
    if !query_ready {
        lines.push("This waits on [query] in step 1.".to_string());
    }
    if graphs.is_empty() {
        lines.push("This waits on a record with a graph (step 2).".to_string());
    }
    out.push(Step {
        id: "ask",
        title: "Ask",
        status: ask_status,
        lines,
        commands: vec![
            format!("ceek-enrich ask {target} \"{question}\""),
            format!("ceek-enrich ask {target} \"{question}\" --json"),
        ],
    });

    // 4. Connect a chat app or an agent.
    out.push(Step {
        id: "connect",
        title: "Connect a chat app or an agent",
        status: Status::Optional,
        lines: vec![
            "Start the door: it serves every record to any app on this machine, with the models \
             in the config file."
                .to_string(),
            "  OpenAI-compatible apps: add http://127.0.0.1:8790/v1 as a connection; each record is the \
             model ceek/<record> (it needs [query]), and with [research] also ceek/<record>/research \
             (and ceek/<record>/research-web with [search])."
                .to_string(),
            "  MCP apps and agents: http://127.0.0.1:8790/mcp, or `ceek-enrich mcp --stdio` for one \
             that starts its own servers."
                .to_string(),
            "  Agents that run commands: `ceek-enrich ask <record> \"<question>\" --json`.".to_string(),
        ],
        commands: vec![
            "ceek-enrich mcp".to_string(),
            "ceek-enrich mcp --stdio".to_string(),
        ],
    });

    // 5. Research.
    out.push(research_step(view, by("research"), &target));
    out
}

/// The research step: deep research works an open question through the
/// `dr` program, with its own model, over the record or the web.
fn research_step(view: &ModelsView, probe: Option<&Probe>, target: &str) -> Step {
    let mut lines = vec![
        "Deep research works an open question no single query can, over a record or the web, \
         in minutes. Its report is research grade, not an answer from the graph: each quote it \
         cites is checked against the record's own words, and its other sentences are the \
         model's."
            .to_string(),
    ];
    match crate::research::dr_command() {
        Ok(dr) => lines.push(format!("The research program: {dr}")),
        Err(e) => lines.push(format!("The research program is missing: {e}")),
    }
    match probe {
        Some(p) if p.model.is_some() || p.base_url.is_some() => lines.push(p.line()),
        _ => lines.extend(
            [
                "No research model yet. Add to the config file (a model on this machine; the run \
                 refuses any other):",
                "  [research]",
                "  model = \"<your chat model>\"",
                "  base_url = \"http://127.0.0.1:8080\"",
                "  # source = \"web\"    # search the web by default, not the record",
            ]
            .map(String::from),
        ),
    }
    match &view.search {
        None => lines.extend(
            [
                "No web search service: research covers the record only. To search the web, add \
                 one (its queries, formed from your question, go to it):",
                "  [search]",
                "  provider = \"searxng\"            # or duckduckgo (no key), brave, tavily",
                "  base_url = \"http://127.0.0.1:8888\"  # your SearXNG, with its JSON format on",
                "  # api_key_env = \"BRAVE_API_KEY\"  # brave and tavily: the variable holding the key",
            ]
            .map(String::from),
        ),
        Some(Ok(w)) => lines.push(format!(
            "[search]: {}{}; a web run's queries go to it.",
            w.provider,
            w.base_url
                .as_deref()
                .map(|u| format!(" at {u}"))
                .unwrap_or_default()
        )),
        Some(Err(e)) => lines.push(format!("[search] cannot be used: {e}")),
    }
    Step {
        id: "research",
        title: "Research",
        status: Status::Optional,
        lines,
        commands: vec![
            format!("ceek-enrich research {target} --question \"<an open question>\""),
            format!("ceek-enrich research {target} --question \"<an open question>\" --source web"),
        ],
    }
}

fn text(first: Option<&crate::first_look::FirstLook>, steps: &[Step]) -> String {
    let mut s = format!(
        "ceek {} — answers from your own documents, every claim cited to its words.\n\
         Data: {}\n",
        env!("CARGO_PKG_VERSION"),
        paths::data_root().display()
    );
    // -- First look with no model, 2 of 2: begin. Before step 1 and not
    // numbered: the steps name each other by number. --
    if let Some(first) = first {
        s.push_str(&format!("\n{}\n", first.title));
        for line in &first.lines {
            s.push_str(&format!("   {line}\n"));
        }
        for c in &first.commands {
            s.push_str(&format!("   $ {c}\n"));
        }
        for line in &first.after {
            s.push_str(&format!("   {line}\n"));
        }
    }
    // -- First look with no model, 2 of 2: end --
    for (n, step) in steps.iter().enumerate() {
        s.push_str(&format!(
            "\n{}. {}  [{}]\n",
            n + 1,
            step.title,
            step.status.word()
        ));
        for line in &step.lines {
            s.push_str(&format!("   {line}\n"));
        }
        for c in &step.commands {
            s.push_str(&format!("   $ {c}\n"));
        }
    }
    s.push_str(&format!("\nEvery command: {} --help\n", program_name()));
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(section: &'static str, ready: bool) -> Probe {
        Probe {
            section,
            role: "",
            model: Some("m".into()),
            base_url: Some("http://127.0.0.1:1".into()),
            reached: Some(if ready {
                Ok(vec!["m".into()])
            } else {
                Err("down".into())
            }),
            access: None,
        }
    }

    #[test]
    fn nothing_set_up_puts_models_next_and_the_rest_waiting() {
        let view = ModelsView::default();
        let steps = steps(&view, &[], &[]);
        let status: Vec<&str> = steps.iter().map(|s| s.status.word()).collect();
        assert_eq!(
            status,
            ["next", "waiting", "waiting", "optional", "optional"]
        );
        assert!(steps[0].lines.iter().any(|l| l.contains("[query]")));
    }

    #[test]
    fn models_answering_and_no_record_points_at_the_sample() {
        let view = ModelsView {
            exists: true,
            ..Default::default()
        };
        let probes = [
            probe("embed", true),
            probe("reader", true),
            probe("query", true),
        ];
        let steps = steps(&view, &probes, &[]);
        assert_eq!(steps[0].status.word(), "done");
        assert_eq!(steps[1].status.word(), "next");
        assert!(steps[1].commands[0].contains(SAMPLE));
    }

    #[test]
    fn a_record_with_a_graph_makes_ask_next_with_that_record() {
        let view = ModelsView {
            exists: true,
            ..Default::default()
        };
        let probes = [
            probe("embed", true),
            probe("reader", true),
            probe("query", true),
        ];
        let steps = steps(&view, &probes, &[("notes".into(), true)]);
        assert_eq!(steps[1].status.word(), "done");
        assert_eq!(steps[2].status.word(), "next");
        assert!(steps[2].commands[0].starts_with("ceek-enrich ask notes "));
    }

    /// The release binary is `ceek`, and the models file stays under
    /// `ceek-enrich/` (`full_install::models_path`): the guide must spell the
    /// commands with the running program and still name the file it reads.
    #[test]
    fn the_help_under_the_release_name_names_no_development_command() {
        let help = respell(crate::USAGE, "ceek");
        assert!(help.starts_with("usage: ceek <verb>"), "{}", &help[..40]);
        // Every `ceek-enrich` left is inside a path or a name, never a
        // command a reader would type.
        for (at, _) in help.match_indices(DEV_PROGRAM) {
            let after = help[at + DEV_PROGRAM.len()..].chars().next();
            assert!(
                matches!(after, Some('/' | '-' | '_')),
                "a development command is left in the help: {:?}",
                &help[at.saturating_sub(40)..(at + 40).min(help.len())]
            );
        }
        assert!(help.contains("ceek-enrich/models.toml"));
    }

    #[test]
    fn the_release_name_respells_commands_and_leaves_the_models_file_path() {
        let path = std::path::PathBuf::from("/home/u/.config/ceek-enrich/models.toml");
        for exists in [false, true] {
            let view = ModelsView {
                path: Some(path.clone()),
                exists,
                ..Default::default()
            };
            let mut steps = steps(&view, &[], &[("notes".into(), false)]);
            spell_program(&mut steps, "ceek");
            let models = steps[0].lines.join("\n");
            assert!(
                models.contains("/home/u/.config/ceek-enrich/models.toml"),
                "the guide names a file the program does not read: {models}"
            );
            for step in &steps {
                for s in step.lines.iter().chain(&step.commands) {
                    assert!(
                        !s.contains("ceek-enrich ") && !s.ends_with("ceek-enrich"),
                        "a command kept the development name: {s}"
                    );
                }
            }
            assert_eq!(steps[0].commands, ["ceek guide"]);
            assert!(
                steps[1]
                    .lines
                    .iter()
                    .any(|l| l.contains("`ceek guide --json`"))
            );
        }
    }

    /// A hosted server that answers is still not ready while the models file
    /// keeps ceek from sending it text: the step stays open and the line says
    /// which line to add. With the line, it is ready and the guide says what
    /// goes to it.
    #[test]
    fn a_hosted_server_is_ready_only_once_its_section_releases_text_to_it() {
        let hosted = |consent: Option<&str>| Probe {
            base_url: Some("https://hosted.invalid/api".into()),
            access: Some(Access {
                on_box: false,
                key_var: Some(("HOSTED_KEY".into(), true)),
                consent: consent.map(String::from),
            }),
            ..probe("reader", true)
        };
        let view = ModelsView {
            exists: true,
            ..Default::default()
        };

        let withheld = hosted(None);
        assert!(!withheld.ready());
        assert!(
            withheld
                .line()
                .contains("add `consent = \"personal\"` under [reader]"),
            "{}",
            withheld.line()
        );
        let steps_now = steps(
            &view,
            &[probe("embed", true), withheld, probe("query", true)],
            &[],
        );
        assert_eq!(steps_now[0].status.word(), "next");
        assert_eq!(steps_now[1].status.word(), "waiting");

        let released = hosted(Some("personal"));
        assert!(released.ready());
        assert!(
            released
                .line()
                .contains("sent text up to `personal` custody"),
            "{}",
            released.line()
        );

        let no_key = Probe {
            access: Some(Access {
                on_box: false,
                key_var: Some(("HOSTED_KEY".into(), false)),
                consent: Some("personal".into()),
            }),
            ..probe("reader", true)
        };
        assert!(!no_key.ready());
        assert!(no_key.line().contains("HOSTED_KEY, which is not set"));
    }

    #[test]
    fn a_long_list_of_models_is_shown_by_its_first_few_and_a_count() {
        let ids: Vec<String> = (0..480).map(|i| format!("m{i}")).collect();
        assert_eq!(listed(&ids[..2]), "m0, m1");
        assert_eq!(listed(&ids), "m0, m1, m2, m3, m4, m5, m6, m7, and 472 more");
        assert_eq!(listed(&[]), "nothing");
    }

    #[test]
    fn an_unreachable_server_is_named_not_ready() {
        let p = probe("query", false);
        assert!(!p.ready());
        assert!(p.line().contains("not reachable: down"));
    }

    fn local(outcome: crate::detect::Outcome) -> crate::detect::Local {
        crate::detect::Local {
            unset: vec!["embed", "reader", "query"],
            tried: vec![crate::detect::Tried {
                port: crate::detect::UsualPort {
                    port: 11434,
                    tool: "Ollama",
                },
                base_url: "http://127.0.0.1:11434".into(),
                outcome,
            }],
        }
    }

    #[test]
    fn no_models_file_and_a_server_answering_writes_the_example_with_its_url_only() {
        let found = local(crate::detect::Outcome::Lists(vec!["chat".into()]));
        let steps = steps_with_local(&ModelsView::default(), &[], &[], &found);
        let lines = &steps[0].lines;
        assert_eq!(steps[0].status.word(), "next");
        assert!(lines.iter().any(|l| l.contains("no models file yet")));
        assert!(lines.iter().any(|l| l.contains("lists: chat")));
        // One example, the found server's: three sections, no placeholder
        // port, and no model chosen.
        // The hosted example that closes the step names its own service; it
        // is no placeholder for a server on this machine.
        let urls: Vec<&String> = lines
            .iter()
            .filter(|l| l.contains("base_url = ") && !l.contains("https://"))
            .collect();
        assert_eq!(urls, ["  base_url = \"http://127.0.0.1:11434\""; 3]);
        assert_eq!(
            lines
                .iter()
                .filter(|l| l.contains("base_url = \"https://"))
                .count(),
            1,
            "the hosted example is shown once, after the found server's"
        );
        assert!(!lines.iter().any(|l| l.contains("model = \"chat\"")));
    }

    #[test]
    fn no_models_file_and_nothing_answering_keeps_the_placeholders_and_names_the_port() {
        let none = local(crate::detect::Outcome::NothingListening);
        let steps = steps_with_local(&ModelsView::default(), &[], &[], &none);
        let lines = &steps[0].lines;
        assert!(lines.iter().any(|l| l.contains("<your chat model>")));
        assert!(lines.iter().any(|l| {
            l.starts_with("No model server answered on this machine")
                && l.contains("11434 (the usual port of Ollama)")
        }));
    }
}
