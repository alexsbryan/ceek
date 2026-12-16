// SPDX-License-Identifier: AGPL-3.0-or-later
//! The consult's equality gate (zoracite c12-stages-graph): a small consult,
//! recorded once through a fake endpoint before consult became a stage
//! graph, replayed from its answer stores with the network refused, gives
//! the same considerations, counts, unread steps, usage and trace, byte for
//! byte.
//!
//! The stores key a call by its request body, so a replay that answers every
//! call is a replay whose every request body is the one recorded: a prompt
//! that differs by one byte is refused by name, and the step that needed it
//! reads `unread`. The fake answers every path a passage can take (the
//! screen's no, a failed screen call, an unquoted passage, a relating that
//! does not speak or fails or holds no JSON until asked again, an unknown
//! relation or stance, a pushback without its evidence, the keep's cut, a
//! second reading that agrees, disagrees, is silent, pushes back pointing to
//! nothing or fails, a words check that strikes, fails or answers `null`),
//! and a search that cannot run.
//!
//! `tests/fixtures/consult_graph/` holds the stores and what the replay gave
//! (`consulted.txt`, the replies' `Debug`, the store's path written
//! `<store>`), pinned by sha256 here. `record_the_consult_baseline`
//! (ignored) writes them again; a re-recording is a behaviour change, and
//! the pins say so in the diff.

use super::*;
use crate::falsify::{Candidate, Text};
use host::{Graph, Host, Knobs};
use kernel_types::Sha256Hash;
use serde_json::json;

/// `record_the_consult_baseline` printed them when it wrote the fixture.
const PINNED: &[(&str, &str)] = &[
    (
        "cheap.jsonl",
        "0e337e6cc63f02f036fcd3b3cb94cc1db6de11f2259c4eeee1e72673ff28caef",
    ),
    (
        "reader.jsonl",
        "1a64d59a74a6aa2c4d2c00a4f8ac5e204627a404422d1b400db4bd4f235a6fd7",
    ),
    (
        "second.jsonl",
        "5050d30872c4257ea36c629664a6b4727186b791219d35834912343aa2c3b46c",
    ),
    (
        "consulted.txt",
        "700cd637b051419125bc1e0c389e13baa2d098bb1ddb9501a6bf0719d94c1495",
    ),
];

const ROLES: [&str; 3] = ["cheap", "reader", "second"];

fn fixtures() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/consult_graph")
}

/// The note's steps: a long first step searched by two queries and its two
/// long sentences, a transition never searched, a step and a list item
/// sharing a query, and a section whose map call fails.
const S0A: &str = "The ledger shows every sailing of the ferry that year.";
const S0B: &str = "The tide tables were wrong at the turn of the tide.";
const S2A: &str = "The harbour master kept his own tables beside the ledger.";
const ITEM: &str = "- The breakwater was rebuilt in the spring of that year.";
const S4A: &str = "The gulls on the breakwater had nothing to do with the late sailings.";
const BROKEN: &str = "The search breaks on this sentence alone, every single time.";

fn note() -> String {
    format!("# Alpha\n\n{S0A} {S0B} Too short.\n\nInterlude.\n\n{S2A}\n{ITEM}\n\n# Beta\n\n{S4A}\n")
}

fn broken_note() -> String {
    format!("# Gamma\n\n{BROKEN}\n")
}

fn paragraph(n: u32) -> String {
    format!("Passage {n:03} holds its own sentence. It says the tide turned at {n}.")
}

/// The second sentence of paragraph `n`.
fn second_sentence(n: u32) -> String {
    format!("It says the tide turned at {n}.")
}

/// The hits each query gives, best first, as (document, paragraph, whether
/// the hit is the paragraph's second sentence alone).
fn run(query: &str) -> Vec<(&'static str, u32, bool)> {
    let d1 = |ns: Vec<u32>| ns.into_iter().map(|n| ("d1", n, false)).collect::<Vec<_>>();
    match query {
        "tide" => d1((100..116).collect()),
        "ledger" => [("ghost", 0, false)]
            .into_iter()
            .chain(d1((200..215).collect()))
            .collect(),
        S0A => d1((300..316).collect()),
        S0B => d1([100].into_iter().chain(401..416).collect()),
        "harbour" => vec![("d2", 500, false), ("d2", 501, false), ("d2", 502, false)],
        S2A => vec![("d2", 500, true), ("d2", 503, false)],
        "gulls" => d1(vec![600, 601]),
        _ => Vec::new(),
    }
}

/// Every paragraph of document `doc` any query gives.
fn numbers_of(doc: &str) -> Vec<u32> {
    let queries = ["tide", "ledger", S0A, S0B, "harbour", S2A, "gulls"];
    let mut ns: Vec<u32> = queries
        .into_iter()
        .flat_map(run)
        .filter(|(d, _, _)| *d == doc)
        .map(|(_, n, _)| n)
        .collect();
    ns.sort_unstable();
    ns.dedup();
    ns
}

/// Two invented texts, their paragraphs numbered, and a document the search
/// names that holds no text.
struct Harbour {
    texts: Vec<(&'static str, String, Text)>,
}

impl Harbour {
    fn new() -> Self {
        let texts = ["d1", "d2"]
            .into_iter()
            .map(|doc| {
                let raw = numbers_of(doc)
                    .into_iter()
                    .map(paragraph)
                    .collect::<Vec<_>>()
                    .join("\n\n");
                let text = Text::new(&raw);
                (doc, raw, text)
            })
            .collect();
        Harbour { texts }
    }

    /// Paragraph `n` of `doc`, or its second sentence, in code points (the
    /// texts are ASCII).
    fn at(&self, doc: &str, n: u32, second: bool) -> (usize, usize) {
        let raw = &self.texts.iter().find(|(d, _, _)| *d == doc).unwrap().1;
        let p = paragraph(n);
        let a = raw.find(&p).unwrap();
        if second {
            let s = second_sentence(n);
            let b = a + p.find(&s).unwrap();
            (b, b + s.len())
        } else {
            (a, a + p.len())
        }
    }
}

#[async_trait::async_trait]
impl Library for Harbour {
    async fn search(&self, query: &str, limit: usize) -> Result<Vec<Candidate>, String> {
        if query.contains("breaks") {
            return Err("the index is down".into());
        }
        Ok(run(query)
            .into_iter()
            .take(limit)
            .map(|(doc, n, second)| Candidate {
                doc: doc.into(),
                range: if doc == "ghost" {
                    (0, 10)
                } else {
                    self.at(doc, n, second)
                },
                text: paragraph(n),
            })
            .collect())
    }

    fn text(&self, doc: &str) -> Option<&Text> {
        self.texts
            .iter()
            .find(|(d, _, _)| *d == doc)
            .map(|(_, _, t)| t)
    }
}

/// The passages a screen prompt lists, by number, in order.
fn numbers(prompt: &str) -> Vec<u32> {
    prompt
        .match_indices("Passage ")
        .filter_map(|(at, _)| prompt.get(at + 8..at + 11)?.parse().ok())
        .collect()
}

/// The passage a relate, second or words prompt reads: the first number
/// after the mark that opens it.
fn reads(prompt: &str) -> u32 {
    let (at, _) = prompt
        .match_indices(">>>")
        .find(|(at, _)| prompt[at + 3..].chars().next().is_some_and(|c| c != ' '))
        .expect("a passage between the marks");
    let rest = &prompt[at + 3..];
    let digits = rest.find(|c: char| c.is_ascii_digit()).unwrap();
    rest[digits..digits + 3].parse().unwrap()
}

/// The step's first three words, as a relate or second prompt shows it.
fn limited(prompt: &str) -> String {
    let at = prompt.find(">>> THE STEP: ").expect("the step's mark") + 14;
    prompt[at..]
        .split_whitespace()
        .take(3)
        .collect::<Vec<_>>()
        .join(" ")
}

const LIMIT: &str = "its own sentence";

/// What the fake endpoint answers a prompt; `None`: the call is refused.
fn answer(prompt: &str) -> Option<String> {
    let fenced = |v: serde_json::Value| Some(format!("```json\n{v}\n```"));
    let related = |relation: &str, stance: &str, strength: Option<u64>, n: u32| {
        let mut v = json!({"speaks": true, "relation": relation, "stance": stance, "party": "",
               "consider": format!("Have you considered passage {n:03}?"), "why": "It bears."});
        if let Some(s) = strength {
            v["strength"] = json!(s);
        }
        v
    };
    let pointing = |mut reading: serde_json::Value, limited: &str| {
        reading["limit"] = json!(LIMIT);
        reading["limited"] = json!(limited);
        reading
    };
    let second = |relation: &str, stance: &str| json!({"speaks": true, "relation": relation, "stance": stance, "party": "a party"});
    if prompt.starts_with("Read this note as an argument") {
        if prompt.contains("[4] (Beta)") {
            return None;
        }
        if prompt.contains("(Gamma)") {
            return fenced(json!({"thesis": "g", "blocks": [{"id": 0, "kind": "framing"}]}));
        }
        return fenced(json!({"thesis": "The tables were wrong.", "blocks": [
            {"id": 0, "question": "Why were the sailings late?", "claim": "c0",
             "qualifiers": ["that year"], "kind": "framing", "names": []},
            {"id": 1, "kind": "heading-or-transition"},
            {"id": 2, "question": "q2", "claim": "c2", "qualifiers": [], "kind": "history",
             "names": ["the harbour master"]},
            {"id": 3, "question": "q3"}
        ]}));
    }
    if prompt.starts_with("You help a librarian") {
        if prompt.contains("THIS SECTION: Alpha") {
            return fenced(json!({"queries": [
                {"block": 0, "q": ["tide", "ledger"]},
                {"block": [2, 3], "q": ["harbour"]}
            ]}));
        }
        if prompt.contains("THIS SECTION: Beta") {
            return fenced(json!({"queries": [
                {"block": 4, "q": ["gulls", "gulls again", "gulls thrice", "a fourth never taken"]}
            ]}));
        }
        return fenced(json!({"queries": []}));
    }
    if prompt.starts_with("You are reading passages") {
        let listed = numbers(prompt);
        if listed.contains(&404) {
            return None;
        }
        if listed.contains(&410) {
            return fenced(json!({"note": "no passages"}));
        }
        let mut out = Vec::new();
        for (p, n) in (1..).zip(&listed) {
            let speaking =
                |quote: String| json!({"p": p, "speaks": true, "says": "s", "quote": quote});
            match n {
                101 | 503 => out.push(json!({"p": p, "speaks": false})),
                102 => out.push(speaking("words found nowhere".into())),
                104 => {
                    out.push(speaking(paragraph(*n)));
                    out.push(speaking(paragraph(*n)));
                }
                109 => out.push(json!({"speaks": true, "says": "no number"})),
                500 => out.push(speaking(second_sentence(500))),
                100 | 200 | 301 | 201 | 302 | 202 | 303 | 203 | 403 | 306 | 107 | 206 | 307
                | 108 | 207 | 308 | 208 | 309 | 110 | 209 | 501 | 600 => {
                    out.push(speaking(paragraph(*n)))
                }
                _ => {}
            }
        }
        if listed.contains(&308) {
            out.push(json!({"p": 9, "speaks": true, "quote": "beyond the listing"}));
            out.push(json!({"p": 0, "speaks": true, "quote": "before the listing"}));
        }
        return fenced(json!({ "passages": out }));
    }
    if prompt.contains("independently: you have not been told") {
        let l = limited(prompt);
        return fenced(match reads(prompt) {
            301 => return None,
            206 => second("refutes", "author"),
            108 => second("supports", "author"),
            309 => second("answers_otherwise", "author"),
            201 | 302 => pointing(second("nuances", "reported"), &l),
            207 => pointing(second("contradicts", "rebutted"), &l),
            203 => json!({"speaks": false, "relation": "nuances", "stance": "reported"}),
            308 => pointing(second("contradicts", "author"), &l),
            500 => second("is_source", "author"),
            501 => pointing(second("nuances", "author"), &l),
            _ => second("supports", "author"),
        });
    }
    if prompt.starts_with("A writer's note, one step of it") {
        let l = limited(prompt);
        let n = reads(prompt);
        return match n {
            303 => Some("I cannot say.".into()),
            107 => None,
            307 if !prompt.ends_with('\n') => Some("Let me think about it.".into()),
            _ => fenced(match n {
                100 | 307 => related("supports", "author", Some(3), n),
                202 | 500 => related("supports", "author", Some(1), n),
                104 | 600 => related("supports", "author", Some(2), n),
                301 | 201 => pointing(related("nuances", "reported", Some(2), n), &l),
                302 | 203 => pointing(related("nuances", "reported", Some(1), n), &l),
                403 => pointing(related("nuances", "reported", None, n), &l),
                206 => pointing(related("nuances", "reported", Some(300), n), &l),
                306 => related("refutes", "author", Some(2), n),
                108 | 309 => pointing(related("answers_otherwise", "author", Some(3), n), &l),
                207 => pointing(related("contradicts", "author", Some(2), n), &l),
                308 => pointing(related("contradicts", "author", Some(1), n), &l),
                208 => related("tests_edge", "author", Some(3), n),
                110 => pointing(
                    related("nuances", "author", Some(3), n),
                    "words the step never says",
                ),
                209 => related("supports", "narrator", Some(5), n),
                501 => pointing(related("nuances", "author", Some(2), n), &l),
                _ => json!({"speaks": false}),
            }),
        };
    }
    if prompt.starts_with("A librarian wrote a short note") {
        let n = reads(prompt);
        return match n {
            302 => None,
            600 => Some("```json\nnull\n```".into()),
            100 => fenced(json!({"consider": ["Have you considered passage 100?"],
                                 "why": ["It bears.", "Words the note never wrote."], "struck": 1})),
            _ => fenced(
                json!({"consider": [format!("Have you considered passage {n:03}?")],
                               "why": ["It bears."], "struck": 0}),
            ),
        };
    }
    panic!("a prompt the fake does not know: {prompt}")
}

/// An OpenAI-shaped chat endpoint on loopback answering [`answer`].
async fn fake_endpoint() -> std::net::SocketAddr {
    use axum::routing::post;
    let route = post(
        |axum::Json(body): axum::Json<serde_json::Value>| async move {
            let prompt = body["messages"]
                .as_array()
                .and_then(|m| m.last())
                .and_then(|m| m["content"].as_str())
                .unwrap_or_default()
                .to_string();
            let Some(content) = answer(&prompt) else {
                return Err(axum::http::StatusCode::BAD_REQUEST);
            };
            Ok(axum::Json(json!({
                "choices": [{"message": {"content": content}, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": prompt.len(), "completion_tokens": content.len()},
            })))
        },
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            axum::Router::new().route("/v1/chat/completions", route),
        )
        .await
        .unwrap();
    });
    addr
}

/// The three endpoints over the stores in `dir`: live against `url` when
/// `live`, else replaying, nothing sent.
fn endpoints(dir: &std::path::Path, url: &str, live: bool) -> [Zai; 3] {
    ROLES.map(|role| {
        let endpoint = oicp_client::zai::Endpoint {
            url: url.into(),
            model: format!("{role}-model"),
            max_concurrency: 4,
            isaura: None,
        };
        let key = live.then(|| "k".to_string());
        Zai::at(endpoint, &dir.join(format!("{role}.jsonl")), key).unwrap()
    })
}

/// The consults the gate replays: the note traced, with the disagreements
/// and a wide keep; the note as the product asks it; and a note whose
/// search cannot run.
fn variants() -> [(&'static str, String, Asked); 3] {
    [
        (
            "traced",
            note(),
            Asked {
                keep_face: 9,
                keep_cite: 3,
                disagreed: true,
                trace: true,
                facts: false,
            },
        ),
        ("plain", note(), Asked::default()),
        (
            "broken",
            broken_note(),
            Asked {
                trace: true,
                ..Asked::default()
            },
        ),
    ]
}

/// Each variant consulted through `zai`, as text: the reply's `Debug` as
/// it was recorded ([`was::of`]), the store's path written `<store>`, then
/// what each store answered.
async fn consulted(zai: &[Zai; 3]) -> String {
    let [cheap, reader, second] = zai;
    let models = Models {
        cheap,
        reader,
        second,
        in_flight: 2,
    };
    let library = Harbour::new();
    let titles: HashMap<String, String> = [("d1".to_string(), "The First Book".to_string())].into();
    let mut out = String::new();
    for (name, text, asked) in variants() {
        let steps = steps(&text, (0, text.chars().count()));
        let got = consult(
            &host::Host::default(),
            &models,
            &library,
            "- The First Book\n- d2",
            &titles,
            &steps,
            asked,
        )
        .await;
        out.push_str(&format!("== {name}\n{:#?}\n", was::of(got)));
    }
    for (role, z) in ROLES.iter().zip(zai) {
        out.push_str(&format!("== {role} (fresh, recorded): {:?}\n", z.counts()));
    }
    out.replace(&fixtures().display().to_string(), "<store>")
}

/// The reply as it was recorded, before the skeleton (zoracite
/// c12-stages-skeleton) gave the facts profile its own members: every
/// member the recording had, in its order, under its type's name, so its
/// `Debug` is the recorded bytes. The members added are the facts
/// profile's, and the legacy profile leaves each empty ([`of`] asserts it),
/// but for the cost per stage, which sums to the usage recorded.
mod was {
    use oicp_types::consult::{
        KeepTrace, Range, Reading, ReadingTrace, Relation, ScreenTrace, Stage, Stance,
        StepAnnotation, Usage, Why, WordsTrace,
    };

    #[derive(Debug)]
    #[allow(dead_code, reason = "read through its Debug")]
    pub struct Consulted {
        found: Vec<Found>,
        disagreed: Vec<Found>,
        withheld: u64,
        unquoted: u64,
        unevidenced: u64,
        unknown_stance: u64,
        unread: Vec<(usize, String)>,
        usage: Usage,
        trace: Vec<StepRead>,
    }

    #[derive(Debug)]
    #[allow(dead_code, reason = "read through its Debug")]
    pub struct Found {
        step: usize,
        doc: String,
        range: (usize, usize),
        relation: Relation,
        stance: Stance,
        party: String,
        consider: String,
        why: String,
        strength: Option<u8>,
        second: Option<Reading>,
    }

    #[derive(Debug)]
    #[allow(dead_code, reason = "read through its Debug")]
    pub struct StepRead {
        step: usize,
        heading: String,
        thesis: String,
        kind: String,
        annotation: Option<StepAnnotation>,
        before: String,
        after: String,
        queries: Vec<String>,
        passages: Vec<PassageTrace>,
    }

    #[derive(Debug)]
    #[allow(dead_code, reason = "read through its Debug")]
    pub struct PassageTrace {
        doc: String,
        title: String,
        window: Range,
        text: String,
        stage: Stage,
        screen: Option<ScreenTrace>,
        shown: Option<String>,
        relate: Option<ReadingTrace>,
        keep: Option<KeepTrace>,
        first: Option<Reading>,
        strength: Option<u8>,
        quote: Option<Range>,
        limit: Option<Range>,
        limited: Option<Range>,
        second: Option<Reading>,
        second_reading: Option<ReadingTrace>,
        words: Option<WordsTrace>,
        why: Option<Why>,
    }

    fn found(f: super::Found) -> Found {
        assert!(
            f.facts.is_none() && f.second_facts.is_none() && f.provenance.is_empty(),
            "the legacy profile finds no facts"
        );
        Found {
            step: f.step,
            doc: f.doc,
            range: f.range,
            relation: f.relation.expect("a legacy consideration has its relation"),
            stance: f.stance.expect("a legacy consideration has its stance"),
            party: f.party,
            consider: f.consider,
            why: f.why,
            strength: f.strength,
            second: f.second,
        }
    }

    fn passage(p: oicp_types::consult::PassageTrace) -> PassageTrace {
        assert!(
            p.facts.is_none() && p.provenance.is_empty(),
            "the legacy profile's trace carries no facts"
        );
        PassageTrace {
            doc: p.doc,
            title: p.title,
            window: p.window,
            text: p.text,
            stage: p.stage,
            screen: p.screen,
            shown: p.shown,
            relate: p.relate,
            keep: p.keep,
            first: p.first,
            strength: p.strength,
            quote: p.quote,
            limit: p.limit,
            limited: p.limited,
            second: p.second,
            second_reading: p.second_reading,
            words: p.words,
            why: p.why,
        }
    }

    /// `got` as it was recorded.
    pub fn of(got: Result<super::Consulted, String>) -> Result<Consulted, String> {
        let c = got?;
        let calls: u64 = c.stages.iter().map(|s| s.calls).sum();
        assert_eq!(calls, c.usage.calls, "the cost per stage sums to the usage");
        Ok(Consulted {
            found: c.found.into_iter().map(found).collect(),
            disagreed: c.disagreed.into_iter().map(found).collect(),
            withheld: c.withheld,
            unquoted: c.unquoted,
            unevidenced: c.unevidenced,
            unknown_stance: c.unknown_stance,
            unread: c.unread,
            usage: c.usage,
            trace: c
                .trace
                .into_iter()
                .map(|s| StepRead {
                    step: s.step,
                    heading: s.heading,
                    thesis: s.thesis,
                    kind: s.kind,
                    annotation: s.annotation,
                    before: s.before,
                    after: s.after,
                    queries: s.queries,
                    passages: s.passages.into_iter().map(passage).collect(),
                })
                .collect(),
        })
    }
}

fn pinned(name: &str) -> String {
    let text = std::fs::read_to_string(fixtures().join(name)).expect("the fixture is in the tree");
    let pin = PINNED
        .iter()
        .find(|(n, _)| *n == name)
        .expect("every fixture is pinned")
        .1;
    assert_eq!(
        Sha256Hash::of_str(&text).to_hex(),
        pin,
        "{name} is not the fixture pinned"
    );
    text
}

/// The first line two texts differ on, by number, for a failure one can
/// read.
fn first_difference(want: &str, got: &str) -> String {
    let (w, g): (Vec<&str>, Vec<&str>) = (want.lines().collect(), got.lines().collect());
    match (0..w.len().max(g.len())).find(|&k| w.get(k) != g.get(k)) {
        Some(k) => format!(
            "line {}:\n  recorded: {:?}\n  replayed: {:?}",
            k + 1,
            w.get(k),
            g.get(k)
        ),
        None => "no line differs".into(),
    }
}

/// The gate: the recorded consult, replayed with the network refused (the
/// endpoints' url is a port nothing listens on, and a replaying endpoint
/// never sends), is the consult recorded, byte for byte.
#[tokio::test]
async fn the_consult_replays_its_recorded_baseline_byte_for_byte() {
    for (name, _) in PINNED {
        pinned(name);
    }
    let want = pinned("consulted.txt");
    let zai = endpoints(&fixtures(), "http://127.0.0.1:9/v1/chat/completions", false);
    let got = consulted(&zai).await;
    assert!(
        zai.iter().all(|z| z.counts().0 == 0),
        "nothing reached the network"
    );
    assert!(
        got == want,
        "the replay is not the recorded consult: {}",
        first_difference(&want, &got)
    );
}

/// Writes `tests/fixtures/consult_graph/` again: each variant consulted live
/// against the fake endpoint into fresh stores, then replayed for
/// `consulted.txt`. Prints the pins.
#[tokio::test]
#[ignore = "re-records the gate's baseline: a behaviour change, made on purpose"]
async fn record_the_consult_baseline() {
    let dir = fixtures();
    std::fs::create_dir_all(&dir).unwrap();
    for role in ROLES {
        let _ = std::fs::remove_file(dir.join(format!("{role}.jsonl")));
    }
    let addr = fake_endpoint().await;
    let live = endpoints(&dir, &format!("http://{addr}/v1/chat/completions"), true);
    consulted(&live).await;
    drop(live);
    let zai = endpoints(&dir, "http://127.0.0.1:9/v1/chat/completions", false);
    let got = consulted(&zai).await;
    std::fs::write(dir.join("consulted.txt"), &got).unwrap();
    for (name, _) in PINNED {
        let text = std::fs::read_to_string(dir.join(name)).unwrap();
        println!("(\"{name}\", \"{}\"),", Sha256Hash::of_str(&text).to_hex());
    }
}

/// Every distinct request the variants send, as the stores key them, asked
/// live of the fake endpoint on fresh stores: the keys, sorted.
async fn asked_keys() -> Vec<String> {
    use axum::routing::post;
    let keys = std::sync::Arc::new(std::sync::Mutex::new(std::collections::BTreeSet::new()));
    let seen = keys.clone();
    let route = post(move |axum::Json(body): axum::Json<serde_json::Value>| {
        let seen = seen.clone();
        async move {
            seen.lock().unwrap().insert(oicp_client::zai::key(&body));
            let prompt = body["messages"]
                .as_array()
                .and_then(|m| m.last())
                .and_then(|m| m["content"].as_str())
                .unwrap_or_default()
                .to_string();
            let Some(content) = answer(&prompt) else {
                return Err(axum::http::StatusCode::BAD_REQUEST);
            };
            Ok(axum::Json(json!({
                "choices": [{"message": {"content": content}, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": prompt.len(), "completion_tokens": content.len()},
            })))
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            axum::Router::new().route("/v1/chat/completions", route),
        )
        .await
        .unwrap();
    });
    let store = tempfile::tempdir().unwrap();
    let live = endpoints(
        store.path(),
        &format!("http://{addr}/v1/chat/completions"),
        true,
    );
    consulted(&live).await;
    let keys = keys.lock().unwrap().iter().cloned().collect();
    keys
}

/// The requests a consult sends are the ones it sent before it was a
/// graph, refused ones among them: the same bodies, byte for byte (a key is
/// the sha256 of the body), and no other. The replay gate cannot see a call
/// added whose failure is silent (a words check refused keeps no words);
/// this test does. Measured on the commit the baseline was recorded on.
#[tokio::test]
async fn the_requests_sent_are_the_ones_sent_before() {
    let keys = asked_keys().await;
    let joined = keys.join("\n");
    println!(
        "requests {} sha256 {}",
        keys.len(),
        Sha256Hash::of_str(&joined).to_hex()
    );
    assert_eq!(
        (keys.len(), Sha256Hash::of_str(&joined).to_hex()),
        (REQUESTS.0, REQUESTS.1.to_string()),
        "the requests sent are not the ones sent before"
    );
}

/// What `the_requests_sent_are_the_ones_sent_before` printed on 40f15ff.
const REQUESTS: (usize, &str) = (
    74,
    "6bff434009efb63b82a62628c59abdb9d13e200712c7c659961ecdcee380f064",
);

// ------------------------------------------- the facts profile, over fakes

/// The facts profile over fakes (zoracite c12-stages-skeleton): its
/// section stages, S1 and S2 are the legacy profile's, answered from the
/// gate's recorded stores with the network refused; every stage after them
/// is its fake, `ports` choosing which. `reads_facts`: the client reads
/// `consult:facts`.
async fn facts_over_fakes(ports: facts::Ports, knobs: Knobs, reads_facts: bool) -> Consulted {
    let zai = endpoints(&fixtures(), "http://127.0.0.1:9/v1/chat/completions", false);
    let [cheap, reader, second] = &zai;
    let models = Models {
        cheap,
        reader,
        second,
        in_flight: 2,
    };
    let host = Host {
        graph: Graph::Facts(ports),
        knobs,
    };
    let note = note();
    let steps = steps(&note, (0, note.chars().count()));
    let titles: HashMap<String, String> = [("d1".to_string(), "The First Book".to_string())].into();
    let asked = Asked {
        disagreed: true,
        trace: true,
        facts: reads_facts,
        ..Asked::default()
    };
    let got = consult(
        &host,
        &models,
        &Harbour::new(),
        "- The First Book\n- d2",
        &titles,
        &steps,
        asked,
    )
    .await
    .unwrap();
    assert!(
        zai.iter().all(|z| z.counts().0 == 0),
        "nothing reached the network"
    );
    got
}

/// The models the gate's endpoints name.
fn model_ids() -> facts::ModelIds<'static> {
    facts::ModelIds {
        cheap: "cheap-model",
        reader: "reader-model",
        second: "second-model",
    }
}

/// The fakes: every passage the screen passes reads as the author on the
/// step's point, holding it fully.
fn fakes() -> facts::Ports {
    facts::Ports {
        // The recorded stores hold the screen's position-keyed batches.
        screen: stages::Screen::Legacy,
        step: facts::StepReader::Fake,
        passage: facts::PassageReader::Fake(extract::Voice::Author),
        bearing: facts::Bearing::Fake(
            oicp_types::consult::Bearing::SamePoint,
            Some(oicp_types::consult::Holding::Fully),
        ),
        calibrate: facts::Calibrate::Fake(80),
        verify: facts::Verify::Fake(facts::Answers::Confirms),
        ..facts::Ports::FIRST
    }
}

/// The count laws and the provenance every facts reply holds, whatever its
/// fakes said:
/// - the trace's stages are the reply's counts;
/// - every consideration carries facts, S7's relation for them and their
///   voice as its stance; a client that reads no facts is given only a
///   relation the second reading confirmed, and one that reads facts every
///   item past S6, nothing withheld;
/// - every passage's provenance is its stages in canonical order with none
///   skipped, a `why` on its last entry alone, and the trace's `why` is the
///   provenance's where the graph stopped it, or why the reply holds it
///   not.
///
/// The count of each way a passage left, by its last stage and why.
fn holds_facts(
    c: &Consulted,
    ports: facts::Ports,
    knobs: &Knobs,
    reads_facts: bool,
) -> std::collections::BTreeMap<String, u64> {
    use oicp_types::consult::{Stage, Why};
    let revs = ports.revs(knobs);
    let order: Vec<&str> = revs.iter().map(|r| r.stage).collect();
    let passages: Vec<&PassageTrace> = c.trace.iter().flat_map(|s| &s.passages).collect();
    let count = |stage: Stage| passages.iter().filter(|p| p.stage == stage).count();
    assert_eq!(count(Stage::Shown), c.found.len(), "returned is found");
    assert_eq!(count(Stage::Withheld) as u64, c.withheld, "withheld");
    assert_eq!(
        count(Stage::Unevidenced) as u64,
        c.unevidenced,
        "unevidenced"
    );
    let past_s6 = passages
        .iter()
        .filter(|p| p.provenance.iter().any(|e| e.stage == "calibrate"))
        .count();
    if reads_facts {
        assert_eq!(c.found.len(), past_s6, "every item past S6 flows");
        assert_eq!((c.withheld, c.disagreed.len()), (0, 0), "nothing withheld");
    }
    for f in c.found.iter().chain(&c.disagreed) {
        let facts = f.facts.as_ref().expect("every consideration carries facts");
        let unchecked = oicp_types::consult::Facts {
            verified: None,
            ..facts.clone()
        };
        assert_eq!(f.relation, facts::relation_of(&unchecked), "S7's: {f:?}");
        assert_eq!(
            f.stance.is_none(),
            facts.voice == oicp_types::consult::Voice::Paratext
        );
        assert!(!f.provenance.is_empty());
        let last = f.provenance.last().unwrap();
        let cut = last.stage == "keep" && last.why == Some(Why::Cut);
        assert_eq!(
            facts.verified.is_none(),
            cut,
            "absent: not checked, cut alone"
        );
        if last.why == Some(Why::SecondFailed) {
            assert_eq!(
                facts.verified,
                Some(oicp_types::consult::Verified::CouldNotJudge),
                "a failure is said"
            );
        }
        assert_eq!(
            f.second_facts.is_some(),
            facts.verified == Some(oicp_types::consult::Verified::Disagreed),
            "the second reading's facts where it disagreed"
        );
        if !reads_facts && c.found.contains(f) {
            assert!(f.relation.is_some());
            assert_eq!(
                facts.verified,
                Some(oicp_types::consult::Verified::Confirmed)
            );
        }
    }
    let mut whys = std::collections::BTreeMap::new();
    for p in &passages {
        let stages: Vec<&str> = p.provenance.iter().map(|e| e.stage.as_str()).collect();
        let at = order
            .iter()
            .position(|o| *o == "retrieve")
            .expect("the graph retrieves");
        assert_eq!(
            stages,
            order[at..at + stages.len()],
            "canonical order, none skipped"
        );
        let (last, before) = p
            .provenance
            .split_last()
            .expect("every passage reached one");
        assert!(
            before.iter().all(|e| e.why.is_none()),
            "the why is the stop's"
        );
        let returned = p.stage == Stage::Shown;
        assert_eq!(returned, p.why.is_none(), "{p:?}");
        match (last.why, returned) {
            (Some(w), false) => assert_eq!(p.why, Some(w), "the graph's stop: {p:?}"),
            (None, false) => assert!(
                matches!(
                    p.why,
                    Some(
                        Why::NoRelation
                            | Why::SecondDisagreed
                            | Why::Falsified
                            | Why::CouldNotJudge
                    )
                ) && !reads_facts,
                "withheld from a client that reads no facts only: {p:?}"
            ),
            (_, true) => {}
        }
        let rev = revs.iter().find(|r| r.stage == last.stage).unwrap();
        assert_eq!((last.adapter.as_str(), &last.rev), (rev.adapter, &rev.rev));
        let name = |w: Why| {
            serde_json::to_value(w)
                .unwrap()
                .as_str()
                .unwrap()
                .to_string()
        };
        let why = last.why.or(p.why).map_or("returned".to_string(), name);
        *whys.entry(format!("{}:{why}", last.stage)).or_insert(0) += 1;
    }
    whys
}

#[tokio::test]
async fn the_facts_profile_runs_end_to_end_over_fakes_with_facts_and_provenance() {
    let ports = fakes();
    let k = Knobs::default();
    let got = facts_over_fakes(ports, k.clone(), false).await;
    let whys = holds_facts(&got, ports, &k, false);
    println!("{whys:?}");
    assert!(!got.found.is_empty(), "something returned");
    for key in [
        "keep:cut",
        "screen:screen_said_no",
        "retrieve:over_cap",
        "screen:screen_failed",
        "verify:returned",
    ] {
        assert!(whys.contains_key(key), "{key}: {whys:?}");
    }
    let truth = ports.revs3(&k, model_ids()).truth;
    for f in &got.found {
        let facts = f.facts.as_ref().unwrap();
        assert_eq!(f.relation, Some(Relation::Supports));
        assert_eq!(
            facts.verified,
            Some(oicp_types::consult::Verified::Confirmed)
        );
        let p = facts.p_right.as_ref().unwrap();
        assert_eq!(p.p, 0.8);
        assert_eq!(
            p.calibration.consulter_rev,
            stages::graph_rev(&ports.revs(&k))
        );
        assert_eq!(p.calibration.truth_rev.as_ref(), Some(&truth));
        assert!(
            f.consider.is_empty() && f.why.is_empty(),
            "no words: facts only"
        );
    }
    // Only the section stages and the screen called, each answered from the
    // store; the fakes call nothing, and the cost per stage says so.
    let called: Vec<&str> = got
        .stages
        .iter()
        .filter(|s| s.calls > 0)
        .map(|s| s.stage.as_str())
        .collect();
    assert_eq!(called, ["map", "queries", "screen"]);
    assert_eq!(
        got.stages.iter().map(|s| s.calls).sum::<u64>(),
        got.usage.calls
    );

    // A client that reads facts is given every item past S6, the cut among
    // them, not checked.
    let all = facts_over_fakes(ports, k.clone(), true).await;
    let whys = holds_facts(&all, ports, &k, true);
    assert!(all.found.len() > got.found.len(), "{whys:?}");
    let cut = all
        .found
        .iter()
        .filter(|f| f.provenance.last().unwrap().why == Some(oicp_types::consult::Why::Cut))
        .count();
    assert_eq!(cut as u64, whys["keep:cut"]);
    assert!(cut > 0);
}

/// Each stage's contract, and each way an item reaches the reply, with the
/// count laws holding whatever the fakes say, for a client that reads no
/// facts and for one that does.
#[tokio::test]
async fn each_facts_stage_holds_its_contract_and_every_item_flows() {
    use oicp_types::consult::{Bearing as B, Holding as H, Verified};
    let k = Knobs::default();
    // (ports, what a client that reads no facts sees of the items, what
    // one that reads them is given)
    let cases: [(facts::Ports, &str, Option<Verified>); 9] = [
        (
            facts::Ports {
                bearing: facts::Bearing::Fake(B::SamePoint, Some(H::Part)),
                ..fakes()
            },
            "verify:no_relation",
            Some(Verified::Confirmed),
        ),
        (
            facts::Ports {
                passage: facts::PassageReader::Fake(extract::Voice::Rebutted),
                ..fakes()
            },
            "verify:no_relation",
            Some(Verified::Confirmed),
        ),
        (
            facts::Ports {
                passage: facts::PassageReader::Fake(extract::Voice::Paratext),
                ..fakes()
            },
            "verify:no_relation",
            Some(Verified::Confirmed),
        ),
        (
            facts::Ports {
                bearing: facts::Bearing::Fake(B::AnotherSide, Some(H::OtherAnswer)),
                ..fakes()
            },
            "verify:no_relation",
            Some(Verified::Confirmed),
        ),
        // S11's first adapter, by the policy's rows only (cec-rc1-defaults):
        // a `not_same_point` item no row matches is cut, never checked.
        (
            facts::Ports {
                bearing: facts::Bearing::Fake(B::NotSamePoint, None),
                ..fakes()
            },
            "keep:cut",
            None,
        ),
        // The same under `by_policy`, which gives it the second reading.
        (
            facts::Ports {
                bearing: facts::Bearing::Fake(B::NotSamePoint, None),
                keep: facts::Keep::ByPolicy,
                ..fakes()
            },
            "verify:no_relation",
            Some(Verified::Confirmed),
        ),
        (
            facts::Ports {
                verify: facts::Verify::Fake(facts::Answers::Falsifies),
                ..fakes()
            },
            "verify:falsified",
            Some(Verified::Falsified {
                span: oicp_types::consult::Range { start: 0, end: 0 },
            }),
        ),
        (
            facts::Ports {
                verify: facts::Verify::Fake(facts::Answers::Disagrees),
                ..fakes()
            },
            "verify:second_disagreed",
            Some(Verified::Disagreed),
        ),
        (
            facts::Ports {
                verify: facts::Verify::Fake(facts::Answers::Fails),
                ..fakes()
            },
            "verify:second_failed",
            Some(Verified::CouldNotJudge),
        ),
    ];
    for (ports, stop, given) in cases {
        let got = facts_over_fakes(ports, k.clone(), false).await;
        let whys = holds_facts(&got, ports, &k, false);
        assert!(got.found.is_empty(), "{stop}: nothing for an old client");
        assert!(whys.contains_key(stop), "{stop}: {whys:?}");
        if stop == "verify:second_disagreed" {
            assert!(!got.disagreed.is_empty(), "returned when asked");
            assert!(got.disagreed.iter().all(|d| d.second_facts.is_some()));
        }
        if stop == "verify:second_failed" {
            assert!(got.unread.iter().any(|(_, why)| why.contains("fake")));
        }
        let all = facts_over_fakes(ports, k.clone(), true).await;
        holds_facts(&all, ports, &k, true);
        assert!(!all.found.is_empty(), "{stop}: every item flows");
        let checked = |f: &Found| f.provenance.last().unwrap().stage == "verify";
        for f in all.found.iter().filter(|f| checked(f)) {
            let v = f.facts.as_ref().unwrap().verified;
            match (v, given) {
                (Some(Verified::Falsified { .. }), Some(Verified::Falsified { .. })) => {}
                (v, g) => assert_eq!(v, g, "{stop}"),
            }
        }
    }
    // The source decided yes: a fact on the item, and S7, which reads only
    // S5's output and the voice, never makes it `is_source`.
    let ports = facts::Ports {
        source: facts::Source::Fake(true),
        ..fakes()
    };
    let got = facts_over_fakes(ports, k.clone(), false).await;
    holds_facts(&got, ports, &k, false);
    assert!(!got.found.is_empty());
    for f in &got.found {
        assert_eq!(f.relation, Some(Relation::Supports));
        assert_eq!(f.facts.as_ref().unwrap().source, Some(true));
    }
    // A budget of nothing to verify: every item cut, given unchecked to a
    // client that reads facts.
    let none = Knobs { keep: 0, ..k };
    let got = facts_over_fakes(fakes(), none.clone(), false).await;
    let whys = holds_facts(&got, fakes(), &none, false);
    assert!(
        got.found.is_empty() && whys.contains_key("keep:cut"),
        "{whys:?}"
    );
    let all = facts_over_fakes(fakes(), none.clone(), true).await;
    holds_facts(&all, fakes(), &none, true);
    assert!(!all.found.is_empty());
    assert!(all
        .found
        .iter()
        .all(|f| f.facts.as_ref().unwrap().verified.is_none()));
}

// ------------------------------------------------------------ the bench

/// The bench over a fake endpoint (zoracite c12-stages-bench): the gate's
/// note and library, the section stages and the screen answered as the
/// gate's fake answers them, and the facts profile's own prompts answered
/// here: each step asserts itself, each passage its window in the author's
/// voice, the binary question pairs them on the same point, held fully,
/// and the graded question on the same point, by its negation.
#[cfg(feature = "bench")]
mod bench_tests {
    use super::*;
    use crate::consult::bench::{Bench, Ledger, Mode, Read};

    /// The window a prompt's frame marks: between its last `>>>` and `<<<` (the
    /// prompts' own instructions name the marks first).
    fn marked(prompt: &str) -> &str {
        match (prompt.rfind(">>>"), prompt.rfind("<<<")) {
            (Some(a), Some(b)) if a + 3 <= b => &prompt[a + 3..b],
            _ => "",
        }
    }

    fn between<'s>(s: &'s str, from: &str, to: &str) -> &'s str {
        let a = s.find(from).map_or(0, |a| a + from.len());
        let b = s[a..].find(to).map_or(s.len(), |b| a + b);
        &s[a..b]
    }

    fn facts_answer(prompt: &str) -> Option<String> {
        let fenced = |v: serde_json::Value| Some(format!("```json\n{v}\n```"));
        if prompt.starts_with("A writer's draft follows") {
            let step = between(prompt, "\n\nTHE STEP:\n", "\n\nAFTER THE STEP:");
            return fenced(json!({"question": "q", "answer": "a",
                "statements": [{"says": step, "anchor": step, "qualifiers": []}]}));
        }
        if prompt.starts_with("You read one passage of a book") {
            let window = marked(prompt);
            return fenced(json!({"statements": [{"says": window, "anchor": window,
                "conditions": [], "voice": "author", "cue": ""}]}));
        }
        if prompt.contains("\n\nTHE PAIRS:\n") {
            return fenced(json!({"holds": "part", "pair": "e1"}));
        }
        if prompt.contains("THE STEP'S ANSWER:") {
            return fenced(
                json!({"statements": [{"step": "s1", "match": "p1", "holds": "same",
                "left_out": [], "unsupported": []}], "answers": "same"}),
            );
        }
        if prompt.contains("THE STEP'S CLAIM:") {
            let step = between(prompt, "\n\nTHE STEP:\n", "\n\nTHE STEP'S QUESTION");
            let window = marked(prompt);
            return fenced(
                json!({"nearest": "p1", "grade": "same point", "holds": "opposite",
                "step_words": step, "passage_words": window}),
            );
        }
        answer(prompt)
    }

    async fn bench_endpoint() -> std::net::SocketAddr {
        use axum::routing::post;
        let route = post(
            |axum::Json(body): axum::Json<serde_json::Value>| async move {
                let prompt = body["messages"]
                    .as_array()
                    .and_then(|m| m.last())
                    .and_then(|m| m["content"].as_str())
                    .unwrap_or_default()
                    .to_string();
                let Some(content) = facts_answer(&prompt) else {
                    return Err(axum::http::StatusCode::BAD_REQUEST);
                };
                Ok(axum::Json(json!({
                    "choices": [{"message": {"content": content}, "finish_reason": "stop"}],
                    "usage": {"prompt_tokens": prompt.len(), "completion_tokens": content.len()},
                })))
            },
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(
                listener,
                axum::Router::new().route("/v1/chat/completions", route),
            )
            .await
            .unwrap();
        });
        addr
    }

    /// The host's graph: the facts profile's real adapters, the screen the
    /// gate's fake answers.
    fn host() -> Host {
        Host {
            graph: Graph::Facts(facts::Ports {
                screen: stages::Screen::Legacy,
                ..facts::Ports::FIRST
            }),
            knobs: Knobs::default(),
        }
    }

    struct World {
        _dir: tempfile::TempDir,
        zai: [Zai; 3],
        library: Harbour,
        titles: HashMap<String, String>,
        steps: Vec<Step>,
    }

    impl World {
        /// Live endpoints on fresh stores against `addr`.
        fn new(addr: std::net::SocketAddr) -> World {
            let dir = tempfile::tempdir().unwrap();
            let zai = endpoints(
                dir.path(),
                &format!("http://{addr}/v1/chat/completions"),
                true,
            );
            let note = note();
            World {
                _dir: dir,
                zai,
                library: Harbour::new(),
                titles: [("d1".to_string(), "The First Book".to_string())].into(),
                steps: steps(&note, (0, note.chars().count())),
            }
        }

        fn models(&self) -> Models<'_> {
            let [cheap, reader, second] = &self.zai;
            Models {
                cheap,
                reader,
                second,
                in_flight: 2,
            }
        }
    }

    fn bench<'a>(host: &'a Host, w: &'a World, models: &'a Models<'a>) -> Bench<'a> {
        Bench {
            host,
            models,
            library: &w.library,
            catalogue: "- The First Book\n- d2",
            titles: &w.titles,
            steps: &w.steps,
        }
    }

    /// The host's own consult, every item returned, recorded into the
    /// stores: what the bench's reads replay.
    async fn baseline(host: &Host, w: &World, models: &Models<'_>) -> Consulted {
        let asked = Asked {
            facts: true,
            trace: true,
            ..Asked::default()
        };
        consult(
            host,
            models,
            &w.library,
            "- The First Book\n- d2",
            &w.titles,
            &w.steps,
            asked,
        )
        .await
        .unwrap()
    }

    fn keys(read: &Read) -> Vec<&str> {
        read.fresh.keys().map(String::as_str).collect()
    }

    /// `swap mode=hold` pays only the swapped stage's calls; `mode=rerun`
    /// re-runs what is downstream of it, and pays nothing upstream. Each
    /// read names its mode.
    #[tokio::test]
    async fn a_held_swap_pays_only_its_stage_and_a_rerun_its_downstream() {
        let addr = bench_endpoint().await;
        let w = World::new(addr);
        let models = w.models();
        let host = host();
        let base = baseline(&host, &w, &models).await;
        assert!(!base.found.is_empty(), "the baseline finds items");
        let b = bench(&host, &w, &models);
        let graded = facts::Swap::Bearing(facts::Bearing::Graded);

        let hold = b.swap(graded, Mode::Hold).await.unwrap();
        assert_eq!(hold.mode, Mode::Hold);
        assert_eq!(keys(&hold), ["bench/bearing"], "only the held stage paid");
        assert!(hold.read > 0 && hold.changed == hold.read, "{hold:?}");
        assert_eq!(hold.items, base.found.len(), "downstream as it was");

        // The rerun, on stores that hold the baseline alone (the held read
        // recorded the graded answers, which a rerun would replay).
        let fresh_world = World::new(addr);
        let fresh_models = fresh_world.models();
        baseline(&host, &fresh_world, &fresh_models).await;
        let rerun = bench(&host, &fresh_world, &fresh_models)
            .swap(graded, Mode::Rerun)
            .await
            .unwrap();
        assert_eq!(rerun.mode, Mode::Rerun);
        assert_eq!(
            keys(&rerun),
            ["bearing", "verify"],
            "the swapped stage and S12 downstream, nothing upstream"
        );
        assert!(rerun.changed > 0, "{rerun:?}");
        // A second held read finds every answer in the store.
        let again = b.swap(graded, Mode::Hold).await.unwrap();
        assert!(again.fresh.is_empty(), "{again:?}");
        assert_eq!(again.changed, hold.changed);
    }

    /// The whole bearing held beside the binary one: its binary question is
    /// the binary adapter's request, answered by the store, so a held read
    /// pays one whole question an item and nothing else; rerun, it pays the
    /// whole questions at S5 and S12's readings downstream, and reads every
    /// item's holding afresh (the fake holds part where binary held fully).
    #[tokio::test]
    async fn a_held_whole_bearing_pays_only_its_whole_question() {
        let addr = bench_endpoint().await;
        let w = World::new(addr);
        let models = w.models();
        let host = host();
        let base = baseline(&host, &w, &models).await;
        let whole = facts::Swap::Bearing(facts::Bearing::Whole);
        let hold = bench(&host, &w, &models)
            .swap(whole, Mode::Hold)
            .await
            .unwrap();
        assert_eq!((hold.mode, hold.adapter), (Mode::Hold, "whole"));
        assert_eq!(keys(&hold), ["bench/bearing"], "only the held stage paid");
        assert!(hold.read > 0 && hold.changed == hold.read, "{hold:?}");
        assert_eq!(
            hold.fresh["bench/bearing"], hold.read as u64,
            "one whole question an item; the binary question from the store"
        );
        assert_eq!(hold.items, base.found.len(), "downstream as it was");
        for f in &base.found {
            assert_eq!(
                f.facts.as_ref().map(|x| x.holding),
                Some(Some(oicp_types::consult::Holding::Fully)),
                "the binary adapter's holding, unmoved by the held read"
            );
        }

        let fresh_world = World::new(addr);
        let fresh_models = fresh_world.models();
        baseline(&host, &fresh_world, &fresh_models).await;
        let rerun = bench(&host, &fresh_world, &fresh_models)
            .swap(whole, Mode::Rerun)
            .await
            .unwrap();
        assert_eq!(rerun.mode, Mode::Rerun);
        assert_eq!(keys(&rerun), ["bearing", "verify"]);
        assert_eq!(rerun.fresh["bearing"], hold.read as u64);
        assert!(rerun.changed > 0, "{rerun:?}");
    }

    /// `cold stage`: the stage's own adapter, its calls on stores that hold
    /// nothing; over a fake that answers alike, its noise floor is nought.
    #[tokio::test]
    async fn a_cold_read_pays_its_stage_on_empty_stores_and_reads_its_noise() {
        let addr = bench_endpoint().await;
        let w = World::new(addr);
        let models = w.models();
        let host = host();
        baseline(&host, &w, &models).await;
        let cold_world = World::new(addr);
        let cold = cold_world.models();
        let b = bench(&host, &w, &models);
        let read = b.cold("bearing", &cold).await.unwrap();
        assert_eq!(
            (read.kind, read.stage, read.mode),
            ("cold", "bearing", Mode::Hold)
        );
        assert_eq!(keys(&read), ["bench/bearing"], "{read:?}");
        assert!(read.read > 0);
        assert_eq!(read.changed, 0, "the fake answers alike: no noise");
        let fresh_on_cold: usize = cold_world.zai.iter().map(|z| z.counts().0).sum();
        assert_eq!(fresh_on_cold as u64, read.fresh["bench/bearing"]);
        assert!(b.cold("source", &cold).await.is_err(), "no model, no noise");
    }

    /// `oracle stage`: the gold adapter over labels held, at S12 and S10,
    /// paying nothing.
    #[tokio::test]
    async fn the_oracle_reads_the_labels_and_pays_nothing() {
        use oicp_types::consult::Holding;
        let addr = bench_endpoint().await;
        let w = World::new(addr);
        let models = w.models();
        let host = host();
        let base = baseline(&host, &w, &models).await;
        // Labels for every other item: the facts the graph found, or its
        // holding negated.
        let rows: Vec<serde_json::Value> = base
            .found
            .iter()
            .enumerate()
            .filter_map(|(k, f)| {
                let facts = f.facts.as_ref()?;
                let text = w.library.text(&f.doc)?.slice(f.range);
                let mut quote = Sha256Hash::of(text.as_bytes()).to_hex();
                quote.truncate(16);
                let holding = if k % 2 == 0 {
                    facts.holding
                } else {
                    Some(Holding::Negation)
                };
                Some(
                    json!({"step_start": w.steps[f.step].range.0, "quote": quote,
                    "bearing": facts.bearing, "holding": holding, "voice": facts.voice}),
                )
            })
            .collect();
        // S12 reads the items the keep kept; S10 every item.
        let kept: Vec<bool> = base
            .found
            .iter()
            .map(|f| f.provenance.last().is_some_and(|e| e.stage == "verify"))
            .collect();
        let disagree = (1..rows.len()).step_by(2).filter(|&k| kept[k]).count();
        let kept = kept.iter().filter(|&&k| k).count();
        let gold = facts::Gold::leak(json!({ "rows": rows }).to_string()).unwrap();
        let b = bench(&host, &w, &models);

        let verify = b.oracle("verify", gold, Mode::Hold).await.unwrap();
        assert_eq!(verify.kind, "oracle");
        assert!(
            verify.fresh.is_empty(),
            "the oracle calls nothing: {verify:?}"
        );
        assert!(kept > 0 && kept < base.found.len(), "the keep cuts");
        assert_eq!(verify.read, kept, "every kept item labelled");
        assert_eq!(verify.changed, disagree, "{verify:?}");
        let calibrate = b.oracle("calibrate", gold, Mode::Hold).await.unwrap();
        assert_eq!(calibrate.read, base.found.len(), "every item labelled");
        assert_eq!(
            calibrate.changed, calibrate.read,
            "uncalibrated, now 0 or 1"
        );
        assert!(b.oracle("bearing", gold, Mode::Hold).await.is_err());
    }

    /// The ledger counts every read it is handed, one line each, numbered.
    #[tokio::test]
    async fn the_ledger_counts_every_read() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = Ledger::at(dir.path().join("ledger.jsonl"));
        assert_eq!(ledger.count().unwrap(), 0);
        let read = Read {
            kind: "swap",
            stage: "bearing",
            adapter: "graded",
            mode: Mode::Hold,
            revs: oicp_types::consult::Revs {
                truth: "t".into(),
                volume: "v".into(),
            },
            items: 3,
            read: 3,
            changed: 1,
            fresh: BTreeMap::new(),
        };
        for n in 1..=3 {
            assert_eq!(ledger.record(&read).unwrap(), n);
        }
        assert_eq!(ledger.count().unwrap(), 3);
        let text = std::fs::read_to_string(dir.path().join("ledger.jsonl")).unwrap();
        let reads: Vec<u64> = text
            .lines()
            .map(|l| {
                serde_json::from_str::<serde_json::Value>(l).unwrap()["read"]
                    .as_u64()
                    .unwrap()
            })
            .collect();
        assert_eq!(reads, [1, 2, 3]);
    }

    /// A product host refuses the bench: told to run it, it does not start,
    /// and the bench's gold adapters cannot be named in its configuration.
    #[test]
    fn a_product_host_refuses_the_bench() {
        use crate::consult::host::{refuse_bench, BENCH_ENV};
        assert!(refuse_bench(None).is_ok() && refuse_bench(Some(" ")).is_ok());
        let err = refuse_bench(Some("1")).unwrap_err();
        assert!(err.contains(BENCH_ENV) && err.contains("refuses"), "{err}");
        for choice in ["verify=gold", "calibrate=gold"] {
            let err = Host::of("facts", choice, "").unwrap_err();
            assert!(err.contains("gold"), "{choice}: {err}");
        }
    }
}

/// A dry run (zoracite c12-stages-tune): the facts profile over the gate's
/// recorded stores, the network refused, writes every request the stores
/// could not answer to its plan, S4's beside S3's though S3 could not be
/// read, each as it would be sent: thinking enabled, 16000 reply tokens,
/// its store key. It asks nothing.
#[tokio::test]
async fn a_dry_run_plans_what_it_would_ask_and_asks_nothing() {
    let zai = endpoints(&fixtures(), "http://127.0.0.1:9/v1/chat/completions", false);
    let [cheap, reader, second] = &zai;
    let models = Models {
        cheap,
        reader,
        second,
        in_flight: 2,
    };
    let host = Host {
        graph: Graph::Facts(facts::Ports {
            screen: stages::Screen::Legacy,
            ..facts::Ports::FIRST
        }),
        knobs: Knobs::default(),
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plan.jsonl");
    let plan = Plan::at(&path).unwrap();
    let hooks = Hooks {
        plan: Some(&plan),
        ..Hooks::default()
    };
    let note = note();
    let steps = steps(&note, (0, note.chars().count()));
    let titles: HashMap<String, String> = [("d1".to_string(), "The First Book".to_string())].into();
    let got = consult_with(
        &host,
        &models,
        &hooks,
        &Harbour::new(),
        "- The First Book\n- d2",
        &titles,
        &steps,
        Asked {
            facts: true,
            ..Asked::default()
        },
    )
    .await
    .unwrap();
    assert!(zai.iter().all(|z| z.counts().0 == 0), "nothing was sent");
    assert!(got.found.is_empty() && !got.unread.is_empty());
    let lines: Vec<serde_json::Value> = std::fs::read_to_string(&path)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let count = |stage: &str| lines.iter().filter(|l| l["stage"] == stage).count();
    assert!(count("step") > 0, "S3 planned");
    assert!(count("passage") > count("step"), "S4 planned past S3");
    // Beside them, the calls the recording itself saw fail (a section's map,
    // a screen batch): planned, as any refused call is. Nothing past S4: S5
    // needs S3's reading.
    let stage = |l: &serde_json::Value| l["stage"].as_str().unwrap().to_string();
    assert!(
        lines
            .iter()
            .all(|l| ["map", "screen", "step", "passage"].contains(&stage(l).as_str())),
        "nothing past S4"
    );
    for l in lines
        .iter()
        .filter(|l| ["step", "passage"].contains(&stage(l).as_str()))
    {
        assert_eq!(
            (l["think"].clone(), l["max_tokens"].clone()),
            (json!(true), json!(16000))
        );
        assert_eq!(l["model"], "reader-model");
        let body = oicp_client::zai::body_for(
            "reader-model",
            "",
            l["prompt"].as_str().unwrap(),
            true,
            16000,
        );
        assert_eq!(
            l["key"],
            oicp_client::zai::key(&body),
            "the key it would be stored by"
        );
    }
}
