// SPDX-License-Identifier: AGPL-3.0-or-later
//! What `guide` finds answering on this machine when the models file is
//! missing or one of `[embed]`, `[reader]`, `[query]` is unset: it asks
//! `GET /v1/models` at 127.0.0.1 on the usual ports of the common local model
//! servers, all at once, and reports each port's answer, so a person who
//! already runs one copies a real URL and real model names, not placeholders.
//!
//! It only looks. It writes no models file, puts no model name in the example
//! it prints, and does not say which listed model makes embeddings: the list
//! does not say, and ceek never picks a model for anyone. A port that did not
//! answer is named, with every port asked.

use std::time::Duration;

use serde_json::{Value, json};

use crate::full_install::ModelsView;

/// The only host asked: this machine. The request goes there directly, with
/// no proxy and no redirect followed (see [`ask`]).
pub(crate) const HOST: &str = "127.0.0.1";

/// How long one port has to answer. Every port is asked at once, so this is
/// also the most the whole look adds to `guide`: a port with nothing
/// listening refuses at once, and only a listener that accepts and then says
/// nothing costs the full wait.
pub(crate) const TIMEOUT: Duration = Duration::from_millis(400);

/// Model ids named per server in the text; `--json` gives every one.
const LISTED: usize = 12;

/// A port asked, and the tool whose default it is. The tool is named in the
/// output only as "the usual port of": any server can listen on any port, so
/// an answer there says nothing about which program gave it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct UsualPort {
    pub port: u16,
    pub tool: &'static str,
}

/// The ports `guide` asks. Each default as its tool states it, read
/// 2026-12-20:
/// - 8080: `llama-server --help`, "--port PORT  port to listen (default: 8080)".
/// - 11434: `ollama serve --help`, "OLLAMA_HOST  IP Address for the ollama
///   server (default 127.0.0.1:11434)".
/// - 1234: LM Studio's OpenAI-compatibility page
///   (lmstudio.ai/docs/developer/openai-compat) writes its examples against
///   `http://localhost:1234/v1`. It does not call 1234 a default, and
///   `lms server start --help` says only that the server runs "on the same
///   port as the last time it was started".
/// - 8000: vLLM's `vllm serve` reference
///   (docs.vllm.ai/en/latest/cli/serve.html), `--port`, "Default: 8000".
pub(crate) const USUAL_PORTS: &[UsualPort] = &[
    UsualPort {
        port: 8080,
        tool: "llama.cpp's llama-server",
    },
    UsualPort {
        port: 11434,
        tool: "Ollama",
    },
    UsualPort {
        port: 1234,
        tool: "LM Studio",
    },
    UsualPort {
        port: 8000,
        tool: "vLLM",
    },
];

/// The sections a first answer needs, each with the note the example carries.
const SECTIONS: [(&str, &str); 3] = [
    ("embed", "turns text into vectors for search"),
    ("reader", "reads each document into claims (install)"),
    ("query", "turns a question into a query (ask)"),
];

/// What one port said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// It answered `/v1/models` with a list: these ids, in its order. The
    /// list may be empty (a server with no model loaded).
    Lists(Vec<String>),
    /// No connection was made: refused, or not taken in time. On loopback
    /// either way no server took it.
    NothingListening,
    /// Something took the connection but gave no model list; why, in words.
    NoList(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tried {
    pub port: UsualPort,
    /// As a models file's `base_url` would name it: `http://127.0.0.1:<port>`.
    pub base_url: String,
    pub outcome: Outcome,
}

/// What a look found. The default is no look: nothing unset, nothing asked.
#[derive(Debug, Default)]
pub(crate) struct Local {
    /// The sections of [`SECTIONS`] with no `model` or no `base_url`, in file
    /// order. Empty when the models file sets all three, and then no port
    /// was asked.
    pub unset: Vec<&'static str>,
    pub tried: Vec<Tried>,
}

/// The sections a models file leaves without a `model` or a `base_url`; all
/// three when there is no file.
pub(crate) fn unset_sections(view: &ModelsView) -> Vec<&'static str> {
    [&view.embed, &view.reader, &view.query]
        .into_iter()
        .zip(SECTIONS)
        .filter(|((model, base_url), _)| model.is_none() || base_url.is_none())
        .map(|(_, (section, _))| section)
        .collect()
}

/// Look, when the file leaves a section unset; otherwise ask nothing, so a
/// machine already set up pays no wait.
pub(crate) async fn look(view: &ModelsView) -> Local {
    let unset = unset_sections(view);
    if unset.is_empty() {
        return Local::default();
    }
    Local {
        unset,
        tried: ask(USUAL_PORTS, TIMEOUT).await,
    }
}

/// Ask every port at once for its model list; one [`Tried`] per port, in the
/// order given.
pub(crate) async fn ask(ports: &[UsualPort], timeout: Duration) -> Vec<Tried> {
    let client = reqwest::Client::builder()
        .timeout(timeout)
        // A connection is given half the wait, so one not made in time is
        // told from a server that connected and then said nothing. On macOS
        // a closed loopback port refuses at once (the test below) and this
        // never runs out. Windows is reported to retry a refused loopback
        // connection for about two seconds; neither Windows nor Linux was
        // run here.
        .connect_timeout(timeout / 2)
        // Loopback only. A proxy from the environment or the system settings
        // would be handed the request for 127.0.0.1, and a redirect could
        // name any host.
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        // No TLS root certificates: this client speaks only plain HTTP to
        // loopback, and loading them was nearly all of the look's cost.
        // Measured in a debug build on an Apple M2 Max, 2026-12-20: the
        // client built in 110 to 130 ms with them and about 1 ms without; a
        // refused GET took under 2 ms.
        .tls_built_in_root_certs(false)
        .build();
    let client = match client {
        Ok(c) => c,
        // Never asked is not "nothing listening": say what stopped the look.
        Err(e) => {
            return ports
                .iter()
                .map(|p| Tried {
                    port: *p,
                    base_url: base_url(p.port),
                    outcome: Outcome::NoList(format!("could not ask: {e}")),
                })
                .collect();
        }
    };
    futures::future::join_all(ports.iter().map(|p| one(&client, *p, timeout))).await
}

fn base_url(port: u16) -> String {
    format!("http://{HOST}:{port}")
}

async fn one(client: &reqwest::Client, port: UsualPort, timeout: Duration) -> Tried {
    let base_url = base_url(port.port);
    let no_answer = || Outcome::NoList(format!("no answer in {} ms", timeout.as_millis()));
    let outcome = match client.get(format!("{base_url}/v1/models")).send().await {
        Err(e) if e.is_connect() => Outcome::NothingListening,
        Err(e) if e.is_timeout() => no_answer(),
        Err(_) => Outcome::NoList("no HTTP answer".to_string()),
        Ok(resp) if !resp.status().is_success() => {
            Outcome::NoList(format!("HTTP {}", resp.status().as_u16()))
        }
        Ok(resp) => match resp.json::<Value>().await {
            Ok(body) => match model_ids(&body) {
                Some(ids) => Outcome::Lists(ids),
                None => Outcome::NoList("JSON, but not a model list".to_string()),
            },
            Err(e) if e.is_timeout() => no_answer(),
            Err(_) => Outcome::NoList("not JSON".to_string()),
        },
    };
    Tried {
        port,
        base_url,
        outcome,
    }
}

/// The ids of an OpenAI model list (`{"object": "list", "data": [{"id": ..}]}`);
/// `None` for JSON that is not one. A `data` of null beside `"object": "list"`
/// is a list of nothing: Ollama 0.24.0 with no model pulled answers exactly
/// `{"object":"list","data":null}` (seen 2026-12-20).
fn model_ids(body: &Value) -> Option<Vec<String>> {
    match body.get("data")? {
        Value::Array(models) => Some(
            models
                .iter()
                .filter_map(|m| m["id"].as_str().map(String::from))
                .collect(),
        ),
        Value::Null if body["object"] == "list" => Some(Vec::new()),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_) => {
            None
        }
    }
}

/// "a", "a and b", "a, b and c".
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The ids for a line of text: control characters dropped (a server nobody
/// named wrote them, and they go to a terminal), and no more than [`LISTED`].
fn listed(ids: &[String]) -> String {
    if ids.is_empty() {
        return "answers, but lists no models (give it one to serve, then run this again)"
            .to_string();
    }
    let shown: Vec<String> = ids
        .iter()
        .take(LISTED)
        .map(|id| id.chars().filter(|c| !c.is_control()).collect())
        .collect();
    let more = ids.len() - shown.len();
    let mut said = format!("lists: {}", shown.join(", "));
    if more > 0 {
        said.push_str(&format!(
            " and {more} more (`ceek-enrich guide --json` lists them all)"
        ));
    }
    said
}

impl Local {
    /// The servers that answered with a model list, each with its ids.
    fn found(&self) -> Vec<(&Tried, &[String])> {
        self.tried
            .iter()
            .filter_map(|t| match &t.outcome {
                Outcome::Lists(ids) => Some((t, ids.as_slice())),
                Outcome::NothingListening | Outcome::NoList(_) => None,
            })
            .collect()
    }

    /// Whether a server answered, so the example can carry its URL.
    pub(crate) fn any_found(&self) -> bool {
        !self.found().is_empty()
    }

    /// "ceek asked /v1/models at 127.0.0.1 on port ..", naming every port.
    fn asked(&self) -> String {
        let ports: Vec<String> = self
            .tried
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let of = if i == 0 { "the usual port of" } else { "of" };
                format!("{} ({of} {})", t.port.port, t.port.tool)
            })
            .collect();
        format!(
            "ceek asked /v1/models at {HOST} on port{} {}",
            if ports.len() == 1 { "" } else { "s" },
            and_list(&ports)
        )
    }

    /// The Models step's lines: nothing when no look was made; otherwise the
    /// servers that answered and the unset sections written with the first
    /// one's URL, or that none answered; every port asked is named either way.
    /// Written with the development name, as every guide line is.
    pub(crate) fn lines(&self) -> Vec<String> {
        if self.unset.is_empty() {
            return Vec::new();
        }
        let found = self.found();
        let mut out = Vec::new();
        // The example is written with the first server that lists a model,
        // or the first to answer when none lists one. Which model goes in
        // which section is not chosen at all.
        let example = found
            .iter()
            .find(|(_, ids)| !ids.is_empty())
            .or(found.first());
        if let Some((first, first_ids)) = example {
            out.push("Answering on this machine now:".to_string());
            for (t, ids) in &found {
                out.push(format!(
                    "  {} (the usual port of {}) {}",
                    t.base_url,
                    t.port.tool,
                    listed(ids)
                ));
            }
            let sections: Vec<String> = self.unset.iter().map(|s| format!("[{s}]")).collect();
            out.push(format!(
                "Written with {}{}, {} would read:",
                first.base_url,
                match (found.len() > 1, first_ids.is_empty()) {
                    (false, _) => "",
                    (true, false) => {
                        " (the first above that lists a model; each section may name any server)"
                    }
                    (true, true) => " (the first above; each section may name any server)",
                },
                and_list(&sections)
            ));
            let mut blank = false;
            for (section, note) in SECTIONS {
                if !self.unset.contains(&section) {
                    continue;
                }
                if blank {
                    out.push(String::new());
                }
                blank = true;
                out.push(format!("  {:<11} # {note}", format!("[{section}]")));
                out.push("  model = \"<a model the server lists>\"".to_string());
                out.push(format!("  base_url = \"{}\"", first.base_url));
            }
            let mut choose = "ceek has not chosen a model: put a name the server lists in each \
                              `model`."
                .to_string();
            if self.unset.contains(&"embed") {
                choose.push_str(
                    " [embed] needs a model that makes embeddings; the list does not say which \
                     one does, and ceek does not guess.",
                );
            }
            out.push(choose);
            out.push(format!(
                "{}. A server on another port or another machine is written the same way.",
                self.asked()
            ));
        } else {
            out.push(format!(
                "No model server answered on this machine: {}. A server on another port or \
                 another machine is written in the file the same way.",
                self.asked()
            ));
        }
        for t in &self.tried {
            if let Outcome::NoList(why) = &t.outcome {
                out.push(format!("  {}: no model list ({why})", t.base_url));
            }
        }
        out
    }

    /// `guide --json`'s `local_servers`: whether a look was made and why,
    /// every port asked with its outcome, and the servers found with every
    /// id they list.
    pub(crate) fn json(&self) -> Value {
        json!({
            "looked": !self.unset.is_empty(),
            "unset_sections": self.unset,
            "host": HOST,
            "tried": self.tried.iter().map(|t| {
                let (outcome, detail) = match &t.outcome {
                    Outcome::Lists(_) => ("lists models", None),
                    Outcome::NothingListening => ("nothing listening", None),
                    Outcome::NoList(why) => ("no model list", Some(why)),
                };
                json!({
                    "port": t.port.port,
                    "usual_port_of": t.port.tool,
                    "base_url": t.base_url,
                    "outcome": outcome,
                    "detail": detail,
                })
            }).collect::<Vec<Value>>(),
            "found": self.found().iter().map(|(t, ids)| json!({
                "base_url": t.base_url,
                "port": t.port.port,
                "usual_port_of": t.port.tool,
                "models": ids,
            })).collect::<Vec<Value>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    use super::*;

    /// What a stub does with each connection.
    #[derive(Clone)]
    enum Reply {
        /// A whole HTTP answer: the status line's tail, extra header lines
        /// (each ending `\r\n`), and the body.
        Http(&'static str, String, String),
        /// Take the connection and say nothing until the stub is dropped.
        Silent,
    }

    /// A server on a loopback port the system chose, answering every request
    /// the same way until dropped; `hits` is each request's first line.
    struct Stub {
        port: u16,
        hits: Arc<Mutex<Vec<String>>>,
        stop: Arc<AtomicBool>,
        task: Option<std::thread::JoinHandle<()>>,
    }

    impl Stub {
        fn start(reply: Reply) -> Stub {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let port = listener.local_addr().unwrap().port();
            let hits = Arc::new(Mutex::new(Vec::new()));
            let stop = Arc::new(AtomicBool::new(false));
            let (seen, stopping) = (hits.clone(), stop.clone());
            let task = std::thread::spawn(move || {
                let mut held = Vec::new();
                while !stopping.load(Ordering::Relaxed) {
                    let Ok((mut stream, _)) = listener.accept() else {
                        std::thread::sleep(Duration::from_millis(2));
                        continue;
                    };
                    // An accepted socket inherits the listener's non-blocking
                    // flag on macOS (tests/ergonomics.rs); block, with a limit.
                    stream.set_nonblocking(false).unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(5)))
                        .unwrap();
                    let (status, headers, body) = match &reply {
                        Reply::Silent => {
                            held.push(stream);
                            continue;
                        }
                        Reply::Http(status, headers, body) => (status, headers, body),
                    };
                    let mut request = Vec::new();
                    let mut bytes = [0; 4096];
                    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                        match stream.read(&mut bytes) {
                            Ok(n) if n > 0 => request.extend_from_slice(&bytes[..n]),
                            _ => break,
                        }
                    }
                    let head = String::from_utf8_lossy(&request);
                    seen.lock()
                        .unwrap()
                        .push(head.lines().next().unwrap_or_default().to_string());
                    // A client that has gone is its own affair, not the stub's.
                    write!(
                        stream,
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{headers}\
                         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .ok();
                }
            });
            Stub {
                port,
                hits,
                stop,
                task: Some(task),
            }
        }

        fn listing(ids: &[&str]) -> Stub {
            let data: Vec<Value> = ids.iter().map(|id| json!({"id": id})).collect();
            Stub::start(Reply::Http(
                "200 OK",
                String::new(),
                json!({"object": "list", "data": data}).to_string(),
            ))
        }

        fn usual(&self) -> UsualPort {
            UsualPort {
                port: self.port,
                tool: "a stub",
            }
        }
    }

    impl Drop for Stub {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            self.task.take().unwrap().join().unwrap();
        }
    }

    /// A loopback port with nothing listening: one the system just gave out,
    /// closed again.
    fn closed_port() -> UsualPort {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        UsualPort {
            port,
            tool: "nothing",
        }
    }

    fn tried(port: u16, tool: &'static str, outcome: Outcome) -> Tried {
        Tried {
            port: UsualPort { port, tool },
            base_url: base_url(port),
            outcome,
        }
    }

    fn ids(names: &[&str]) -> Outcome {
        Outcome::Lists(names.iter().map(|s| s.to_string()).collect())
    }

    #[tokio::test]
    async fn a_server_that_lists_models_is_found_at_v1_models_with_its_ids() {
        let stub = Stub::listing(&["chat-a", "embed-b"]);
        let got = ask(&[stub.usual()], Duration::from_secs(5)).await;
        assert_eq!(
            got,
            [tried(stub.port, "a stub", ids(&["chat-a", "embed-b"]))]
        );
        assert_eq!(got[0].base_url, format!("http://127.0.0.1:{}", stub.port));
        assert_eq!(*stub.hits.lock().unwrap(), ["GET /v1/models HTTP/1.1"]);
    }

    #[tokio::test]
    async fn a_port_with_nothing_listening_says_so_without_waiting_out_the_timeout() {
        let port = closed_port();
        let start = Instant::now();
        let got = ask(&[port], Duration::from_secs(20)).await;
        let took = start.elapsed();
        assert_eq!(
            got,
            [tried(port.port, "nothing", Outcome::NothingListening)]
        );
        assert!(took < Duration::from_secs(5), "took {took:?}");
    }

    #[tokio::test]
    async fn every_port_is_asked_at_once_so_silent_listeners_cost_one_wait_between_them() {
        let stubs = [
            Stub::start(Reply::Silent),
            Stub::start(Reply::Silent),
            Stub::start(Reply::Silent),
            Stub::start(Reply::Silent),
        ];
        let ports: Vec<UsualPort> = stubs.iter().map(Stub::usual).collect();
        let wait = Duration::from_millis(500);
        let start = Instant::now();
        let got = ask(&ports, wait).await;
        let took = start.elapsed();
        for t in &got {
            assert_eq!(t.outcome, Outcome::NoList("no answer in 500 ms".into()));
        }
        assert_eq!(got.len(), 4);
        // One after another would be four waits, two seconds.
        assert!(took >= wait, "took {took:?}");
        assert!(took < wait * 3, "took {took:?}");
    }

    #[tokio::test]
    async fn an_answer_that_is_not_a_model_list_is_named_and_is_not_a_server_found() {
        let not_found = Stub::start(Reply::Http("404 Not Found", String::new(), "{}".into()));
        let other_json = Stub::start(Reply::Http(
            "200 OK",
            String::new(),
            r#"{"status":"ok"}"#.into(),
        ));
        let a_page = Stub::start(Reply::Http(
            "200 OK",
            String::new(),
            "<html>hi</html>".into(),
        ));
        let ports = [not_found.usual(), other_json.usual(), a_page.usual()];
        let got = ask(&ports, Duration::from_secs(5)).await;
        let outcomes: Vec<&Outcome> = got.iter().map(|t| &t.outcome).collect();
        assert_eq!(
            outcomes,
            [
                &Outcome::NoList("HTTP 404".into()),
                &Outcome::NoList("JSON, but not a model list".into()),
                &Outcome::NoList("not JSON".into()),
            ]
        );
        let local = Local {
            unset: vec!["embed"],
            tried: got,
        };
        assert!(!local.any_found());
        assert!(local.json()["found"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_redirect_is_not_followed_so_the_look_stays_on_the_port_asked() {
        let elsewhere = Stub::listing(&["m"]);
        let redirecting = Stub::start(Reply::Http(
            "302 Found",
            format!(
                "Location: http://127.0.0.1:{}/v1/models\r\n",
                elsewhere.port
            ),
            String::new(),
        ));
        let got = ask(&[redirecting.usual()], Duration::from_secs(5)).await;
        assert_eq!(got[0].outcome, Outcome::NoList("HTTP 302".into()));
        assert!(elsewhere.hits.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_models_file_with_every_section_set_asks_nothing() {
        let set = || {
            (
                Some("m".to_string()),
                Some("http://127.0.0.1:1".to_string()),
            )
        };
        let view = ModelsView {
            exists: true,
            embed: set(),
            reader: set(),
            query: set(),
            ..Default::default()
        };
        let local = look(&view).await;
        assert!(local.unset.is_empty() && local.tried.is_empty());
        assert!(local.lines().is_empty());
        assert_eq!(local.json()["looked"], false);
    }

    #[test]
    fn the_unset_sections_are_those_missing_a_model_or_a_base_url() {
        assert_eq!(
            unset_sections(&ModelsView::default()),
            ["embed", "reader", "query"]
        );
        let view = ModelsView {
            exists: true,
            embed: (Some("e".into()), Some("http://127.0.0.1:1".into())),
            reader: (None, Some("http://127.0.0.1:1".into())),
            query: (Some("q".into()), None),
            ..Default::default()
        };
        assert_eq!(unset_sections(&view), ["reader", "query"]);
    }

    #[test]
    fn nothing_answering_is_said_with_every_port_asked() {
        let local = Local {
            unset: vec!["embed", "reader", "query"],
            tried: vec![
                tried(8080, "llama.cpp's llama-server", Outcome::NothingListening),
                tried(11434, "Ollama", Outcome::NothingListening),
                tried(8000, "vLLM", Outcome::NoList("HTTP 404".into())),
            ],
        };
        assert_eq!(
            local.lines(),
            [
                "No model server answered on this machine: ceek asked /v1/models at 127.0.0.1 on \
                 ports 8080 (the usual port of llama.cpp's llama-server), 11434 (of Ollama) and \
                 8000 (of vLLM). A server on another port or another machine is written in the \
                 file the same way.",
                "  http://127.0.0.1:8000: no model list (HTTP 404)",
            ]
        );
        let json = local.json();
        assert_eq!(json["looked"], true);
        assert!(json["found"].as_array().unwrap().is_empty());
        let ports: Vec<u64> = json["tried"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["port"].as_u64().unwrap())
            .collect();
        assert_eq!(ports, [8080, 11434, 8000]);
        assert_eq!(json["tried"][0]["outcome"], "nothing listening");
        assert_eq!(json["tried"][2]["outcome"], "no model list");
        assert_eq!(json["tried"][2]["detail"], "HTTP 404");
    }

    #[test]
    fn a_server_found_fills_the_url_and_leaves_every_model_for_the_person_to_choose() {
        let local = Local {
            unset: vec!["embed", "reader", "query"],
            tried: vec![
                tried(8080, "llama.cpp's llama-server", Outcome::NothingListening),
                tried(11434, "Ollama", ids(&["qwen-chat", "qwen-embedding"])),
            ],
        };
        assert!(local.any_found());
        assert_eq!(
            local.lines(),
            [
                "Answering on this machine now:",
                "  http://127.0.0.1:11434 (the usual port of Ollama) lists: qwen-chat, \
                 qwen-embedding",
                "Written with http://127.0.0.1:11434, [embed], [reader] and [query] would read:",
                "  [embed]     # turns text into vectors for search",
                "  model = \"<a model the server lists>\"",
                "  base_url = \"http://127.0.0.1:11434\"",
                "",
                "  [reader]    # reads each document into claims (install)",
                "  model = \"<a model the server lists>\"",
                "  base_url = \"http://127.0.0.1:11434\"",
                "",
                "  [query]     # turns a question into a query (ask)",
                "  model = \"<a model the server lists>\"",
                "  base_url = \"http://127.0.0.1:11434\"",
                "ceek has not chosen a model: put a name the server lists in each `model`. \
                 [embed] needs a model that makes embeddings; the list does not say which one \
                 does, and ceek does not guess.",
                "ceek asked /v1/models at 127.0.0.1 on ports 8080 (the usual port of llama.cpp's \
                 llama-server) and 11434 (of Ollama). A server on another port or another \
                 machine is written the same way.",
            ]
        );
        // No listed id is ever written into a section, even the one named
        // like an embedding model.
        for line in local.lines().iter().filter(|l| l.contains("model = ")) {
            assert_eq!(line, "  model = \"<a model the server lists>\"");
        }
        let json = local.json();
        assert_eq!(
            json["found"],
            json!([{
                "base_url": "http://127.0.0.1:11434",
                "port": 11434,
                "usual_port_of": "Ollama",
                "models": ["qwen-chat", "qwen-embedding"],
            }])
        );
        assert_eq!(json["tried"][1]["outcome"], "lists models");
    }

    #[test]
    fn only_the_unset_sections_are_written_with_the_first_server_that_lists_a_model() {
        let local = Local {
            unset: vec!["query"],
            tried: vec![
                tried(11434, "Ollama", ids(&[])),
                tried(1234, "LM Studio", ids(&["a"])),
            ],
        };
        assert_eq!(
            local.lines(),
            [
                "Answering on this machine now:",
                "  http://127.0.0.1:11434 (the usual port of Ollama) answers, but lists no models \
                 (give it one to serve, then run this again)",
                "  http://127.0.0.1:1234 (the usual port of LM Studio) lists: a",
                "Written with http://127.0.0.1:1234 (the first above that lists a model; each \
                 section may name any server), [query] would read:",
                "  [query]     # turns a question into a query (ask)",
                "  model = \"<a model the server lists>\"",
                "  base_url = \"http://127.0.0.1:1234\"",
                "ceek has not chosen a model: put a name the server lists in each `model`.",
                "ceek asked /v1/models at 127.0.0.1 on ports 11434 (the usual port of Ollama) and \
                 1234 (of LM Studio). A server on another port or another machine is written the \
                 same way.",
            ]
        );
    }

    #[test]
    fn a_server_that_lists_nothing_is_still_a_server_found_and_the_example_carries_its_url() {
        let local = Local {
            unset: vec!["embed"],
            tried: vec![tried(11434, "Ollama", ids(&[]))],
        };
        assert!(local.any_found());
        assert!(
            local
                .lines()
                .contains(&"  base_url = \"http://127.0.0.1:11434\"".to_string())
        );
    }

    #[test]
    fn with_no_server_listing_a_model_the_example_is_the_first_and_does_not_say_it_lists_one() {
        let local = Local {
            unset: vec!["query"],
            tried: vec![
                tried(11434, "Ollama", ids(&[])),
                tried(1234, "LM Studio", ids(&[])),
            ],
        };
        assert_eq!(
            local.lines()[3],
            "Written with http://127.0.0.1:11434 (the first above; each section may name any \
             server), [query] would read:"
        );
    }

    #[test]
    fn a_null_list_is_an_empty_list_and_other_json_is_not_a_list() {
        assert_eq!(
            model_ids(&json!({"object": "list", "data": null})),
            Some(vec![])
        );
        assert_eq!(model_ids(&json!({"data": null})), None);
        assert_eq!(model_ids(&json!({"data": "x"})), None);
        assert_eq!(model_ids(&json!({"status": "ok"})), None);
    }

    #[test]
    fn a_long_list_is_cut_in_the_text_and_whole_in_the_json_and_control_characters_are_dropped() {
        let many: Vec<String> = (0..15).map(|i| format!("m{i}\u{1b}[31m")).collect();
        let local = Local {
            unset: vec!["embed"],
            tried: vec![tried(11434, "Ollama", Outcome::Lists(many))],
        };
        let line = &local.lines()[1];
        assert!(
            line.ends_with(
                "m10[31m, m11[31m and 3 more (`ceek-enrich guide --json` lists them all)"
            ),
            "{line}"
        );
        assert!(!line.contains('\u{1b}'));
        assert_eq!(
            local.json()["found"][0]["models"].as_array().unwrap().len(),
            15
        );
    }
}
