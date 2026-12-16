// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;
use oicp_types::consult::{Stage, Why};

#[test]
fn a_document_is_cut_into_paragraphs_and_list_items_under_their_headings() {
    let text = "# One\n\nA first paragraph.\nIts second line.\n\n1. An item.\n2. Another item.\n\n## Two\n\n- A bullet.\n";
    let got = steps(text, (0, text.chars().count()));
    let texts: Vec<_> = got
        .iter()
        .map(|s| (s.heading.as_str(), s.text.as_str()))
        .collect();
    assert_eq!(
        texts,
        [
            ("One", "A first paragraph.\nIts second line."),
            ("One", "1. An item."),
            ("One", "2. Another item."),
            ("Two", "- A bullet."),
        ]
    );
    let chars: Vec<char> = text.chars().collect();
    for s in &got {
        let at: String = chars[s.range.0..s.range.1].iter().collect();
        assert_eq!(
            at.trim(),
            s.text,
            "a step's range is its text, in code points"
        );
    }
}

#[test]
fn a_stretch_keeps_only_the_steps_it_overlaps() {
    let text = "First.\n\nSecond.\n\nThird.";
    let second = text.find("Second").unwrap();
    let got = steps(text, (second, second + 3));
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].text, "Second.");
}

#[test]
fn a_quotation_is_found_typography_and_white_space_aside() {
    let book: Vec<char> = "He said \u{201c}the land\u{2019}s rent\u{201d}\n   rises\u{2014}always."
        .chars()
        .collect();
    let at = locate(&book, (0, book.len()), "\"the land's rent\" rises-always").expect("found");
    let s: String = book[at.0..at.1].iter().collect();
    assert_eq!(
        s,
        "\u{201c}the land\u{2019}s rent\u{201d}\n   rises\u{2014}always"
    );
    assert_eq!(
        locate(&book, (0, book.len()), "the land's wages"),
        None,
        "words that differ are not found"
    );
    assert_eq!(
        locate(&book, (0, 5), "the land"),
        None,
        "only inside the window"
    );
}

#[test]
fn only_verbatim_pieces_are_kept_of_the_words() {
    let said = "Have you considered Smith?   It backs   the step.";
    let kept = serde_json::json!(["It backs the step.", "It proves the step."]);
    assert_eq!(verbatim_pieces(said, Some(&kept)), "It backs the step.");
    assert_eq!(verbatim_pieces(said, None), "");
}

#[test]
fn a_request_and_a_reply_without_the_new_members_are_the_bytes_they_were() {
    use oicp_types::consult::{ConsultRequest, ConsultResponse};
    let request = r#"{"text":"A note.","stretch":{"start":0,"end":3},"corpora":["c"]}"#;
    let read: ConsultRequest = serde_json::from_str(request).unwrap();
    assert_eq!(serde_json::to_string(&read).unwrap(), request);
    let reply = concat!(
        r#"{"considerations":[{"step":{"start":0,"end":10},"span":{"corpus_id":"c","#,
        r#""document":{"text_sha256":"ab","extractor":"x@1","source":{"id":"s","sha256":null}},"#,
        r#""start":3,"end":9,"exact":"e","prefix":"p","suffix":"s"},"#,
        r#""relation":"nuances","stance":"reported","party":"Smith","#,
        r#""words":{"consider":"Have you considered it?","why":"It bears."}}],"#,
        r#""withheld":2,"unquoted":1,"consulter":"m","#,
        r#""usage":{"calls":3,"tokens_in":4,"tokens_out":5}}"#
    );
    let read: ConsultResponse = serde_json::from_str(reply).unwrap();
    assert_eq!(serde_json::to_string(&read).unwrap(), reply);
}

#[test]
fn a_first_reading_whose_stance_is_unknown_is_withheld_never_read_as_the_authors() {
    let first = serde_json::json!({"speaks": true, "relation": "nuances", "stance": "narrator"});
    let author = serde_json::json!({"speaks": true, "relation": "nuances", "stance": "author"});
    assert_eq!(outcome(&first, &author), Outcome::Withheld);
    let none = serde_json::json!({"speaks": true, "relation": "nuances"});
    assert_eq!(outcome(&none, &author), Outcome::Withheld);
}

#[test]
fn a_second_reading_is_agreed_disagreed_or_withheld() {
    let reading = |relation, stance| Reading { relation, stance };
    let first = serde_json::json!({"speaks": true, "relation": "nuances", "stance": "reported"});
    let second = |speaks: bool, relation: &str, stance: &str| serde_json::json!({"speaks": speaks, "relation": relation, "stance": stance});
    let nuances = reading(Relation::Nuances, Stance::Reported);
    assert_eq!(
        outcome(&first, &second(true, "nuances", "reported")),
        Outcome::Agreed(nuances)
    );
    assert_eq!(
        outcome(&first, &second(true, "supports", "reported")),
        Outcome::Disagreed {
            first: nuances,
            second: reading(Relation::Supports, Stance::Reported)
        },
        "another relation"
    );
    assert_eq!(
        outcome(&first, &second(true, "nuances", "rebutted")),
        Outcome::Disagreed {
            first: nuances,
            second: reading(Relation::Nuances, Stance::Rebutted)
        },
        "another stance"
    );
    for (withheld, why) in [
        (second(false, "nuances", "reported"), "it did not speak"),
        (
            serde_json::json!({"relation": "nuances", "stance": "reported"}),
            "it did not say it speaks",
        ),
        (second(true, "refutes", "reported"), "a relation unknown"),
        (second(true, "nuances", "narrator"), "a stance unknown"),
        (second(true, "", ""), "neither given"),
    ] {
        assert_eq!(outcome(&first, &withheld), Outcome::Withheld, "{why}");
    }
}

#[test]
fn the_new_members_read_back_as_they_were_written() {
    use oicp_types::consult::{ConsultRequest, ConsultResponse};
    let request =
        r#"{"text":"A note.","corpora":["c"],"keep":{"face":6,"cite":3},"disagreed":true}"#;
    let read: ConsultRequest = serde_json::from_str(request).unwrap();
    assert_eq!(read.keep.map(|k| (k.face, k.cite)), Some((6, 3)));
    assert!(read.disagreed);
    assert_eq!(serde_json::to_string(&read).unwrap(), request);
    let consideration = concat!(
        r#"{"step":{"start":0,"end":10},"span":{"corpus_id":"c","#,
        r#""document":{"text_sha256":"ab","extractor":"x@1","source":{"id":"s","sha256":null}},"#,
        r#""start":3,"end":9,"exact":"e","prefix":"p","suffix":"s"},"#,
        r#""relation":"nuances","stance":"reported","#,
        r#""words":{"consider":"","why":""},"strength":4"#
    );
    let reply = format!(
        concat!(
            r#"{{"considerations":[{c}}}],"withheld":1,"#,
            r#""disagreed":[{c},"second":{{"relation":"supports","stance":"author"}}}}],"#,
            r#""unquoted":0,"consulter":"m","usage":{{"calls":0,"tokens_in":0,"tokens_out":0}}}}"#
        ),
        c = consideration
    );
    let read: ConsultResponse = serde_json::from_str(&reply).unwrap();
    assert_eq!(read.considerations[0].strength, Some(4));
    assert_eq!(read.considerations[0].second, None);
    assert_eq!(
        read.disagreed[0].second,
        Some(Reading {
            relation: Relation::Supports,
            stance: Stance::Author
        })
    );
    assert_eq!(serde_json::to_string(&read).unwrap(), reply);
}

#[test]
fn the_trace_reads_back_as_it_was_written_and_is_absent_unasked() {
    use oicp_types::consult::{ConsultRequest, ConsultResponse};
    let request = r#"{"text":"A note.","corpora":["c"],"trace":true}"#;
    let read: ConsultRequest = serde_json::from_str(request).unwrap();
    assert!(read.trace);
    assert_eq!(serde_json::to_string(&read).unwrap(), request);
    let unasked: ConsultRequest =
        serde_json::from_str(r#"{"text":"A note.","corpora":["c"]}"#).unwrap();
    assert!(!unasked.trace);
    let reply = concat!(
        r#"{"considerations":[],"withheld":0,"unquoted":0,"consulter":"m","#,
        r#""usage":{"calls":0,"tokens_in":0,"tokens_out":0},"#,
        r#""trace":[{"step":{"start":0,"end":7},"queries":["q"],"passages":["#,
        r#"{"doc":"ab","window":{"start":0,"end":5},"text":"Text.","stage":"over_cap"},"#,
        r#"{"doc":"ab","window":{"start":7,"end":12},"text":"More.","stage":"withheld","#,
        r#""first":{"relation":"nuances","stance":"reported"},"strength":2,"#,
        r#""quote":{"start":7,"end":11},"second":{"relation":"supports","stance":"author"}}]},"#,
        r#"{"step":{"start":9,"end":12},"queries":[],"passages":[]}]}"#
    );
    let read: ConsultResponse = serde_json::from_str(reply).unwrap();
    assert_eq!(read.trace.len(), 2);
    assert_eq!(read.trace[0].passages[0].stage, Stage::OverCap);
    assert_eq!(read.trace[0].passages[1].stage, Stage::Withheld);
    assert_eq!(serde_json::to_string(&read).unwrap(), reply);
    let mut untraced = read;
    untraced.trace.clear();
    assert!(
        !serde_json::to_string(&untraced).unwrap().contains("trace"),
        "a reply without a trace has no member for it"
    );
}

/// A step of two long sentences and a short one. The queries model asks
/// `a`, `b` and the first long sentence; the second is searched as the
/// step's own, the short one never.
const FIRST: &str = "The ledger shows every sailing of the ferry that year.";
const SECOND: &str = "The tide tables were wrong at the turn of the tide.";

/// The hits each query gives, best first: `a` gives 100..=115, `b`
/// 200..=215, the first sentence 300..=315, the second 100 (read already)
/// then 401..=415.
fn run(query: &str) -> Vec<u32> {
    match query {
        "a" => (100..116).collect(),
        "b" => (200..216).collect(),
        FIRST => (300..316).collect(),
        SECOND => [100].into_iter().chain(401..416).collect(),
        _ => Vec::new(),
    }
}

/// The passages in the order the reader is shown them: in turns by rank,
/// each once.
fn in_turns() -> Vec<u32> {
    let runs: Vec<Vec<u32>> = ["a", "b", FIRST, SECOND].map(run).into();
    let mut order = Vec::new();
    for rank in 0..16 {
        for n in runs.iter().filter_map(|r| r.get(rank)) {
            if !order.contains(n) {
                order.push(*n);
            }
        }
    }
    order
}

fn paragraph(n: u32) -> String {
    format!("Passage {n:03} holds its own sentence.")
}

/// A library of one invented text, its paragraphs numbered, whose search
/// answers each query with [`run`].
struct Numbered {
    text: crate::falsify::Text,
    raw: String,
}

impl Numbered {
    fn new() -> Self {
        let mut numbers: Vec<u32> = ["a", "b", FIRST, SECOND]
            .into_iter()
            .flat_map(run)
            .collect();
        numbers.sort_unstable();
        numbers.dedup();
        let raw = numbers
            .into_iter()
            .map(paragraph)
            .collect::<Vec<_>>()
            .join("\n\n");
        Numbered {
            text: crate::falsify::Text::new(&raw),
            raw,
        }
    }

    /// Paragraph `n`'s range, in code points (the text is ASCII).
    fn at(&self, n: u32) -> (usize, usize) {
        let p = paragraph(n);
        let a = self.raw.find(&p).unwrap();
        (a, a + p.len())
    }
}

#[async_trait::async_trait]
impl Library for Numbered {
    async fn search(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<crate::falsify::Candidate>, String> {
        assert_eq!(limit, TOP);
        Ok(run(query)
            .into_iter()
            .take(limit)
            .map(|n| crate::falsify::Candidate {
                doc: "d".into(),
                range: self.at(n),
                text: paragraph(n),
            })
            .collect())
    }

    fn text(&self, doc: &str) -> Option<&crate::falsify::Text> {
        (doc == "d").then_some(&self.text)
    }
}

/// The passages a prompt holds, by number, in order.
fn numbers(prompt: &str) -> Vec<u32> {
    prompt
        .match_indices("Passage ")
        .filter_map(|(at, _)| prompt.get(at + 8..at + 11)?.parse().ok())
        .collect()
}

/// The passage a relate or second prompt reads, by its number.
fn reads(prompt: &str) -> u32 {
    let at = prompt
        .find(">>>Passage ")
        .expect("a passage between the marks")
        + 11;
    prompt[at..at + 3].parse().unwrap()
}

/// The words every pushback reading points to: the passage's (in every
/// paragraph) and the step's (in [`FIRST`]).
const LIMIT: &str = "its own sentence";
const LIMITED: &str = "every sailing";

/// What the fake endpoint answers each call; `queried`: whether the queries
/// call gives the step any.
///
/// The screen hears 100, 102, 200, 201 (the first call's), 202 (the
/// second's), 108 (the fourth's, its last), 309 and 110 (the fifth's), 210,
/// 111 and 112 (the sixth's) speak, and 101 not. 102's quotation is not in
/// it; 200's relating does not speak. Related: 100 and 202 back the step,
/// 100 the stronger; 201, 108, 309 and 111 push back, pointing to their
/// evidence; 110 pushes back pointing to step words the step never says,
/// and 210 points to none; 112 backs it, strongest of all, in a stance the
/// host does not know. The second reading agrees on 100, 108 and 309, reads
/// 201 otherwise, and pushes back on 111 pointing to nothing.
fn answer(prompt: &str, queried: bool) -> serde_json::Value {
    use serde_json::json;
    let related = |relation: &str, stance: &str, strength: u8, n: u32| {
        json!({"speaks": true, "relation": relation, "stance": stance, "party": "",
               "consider": format!("Have you considered passage {n:03}?"), "why": "It bears.",
               "strength": strength})
    };
    let pointing = |mut reading: serde_json::Value, limit: &str, limited: &str| {
        reading["limit"] = json!(limit);
        reading["limited"] = json!(limited);
        reading
    };
    let second = |relation: &str, stance: &str| json!({"speaks": true, "relation": relation, "stance": stance, "party": ""});
    if prompt.starts_with("Read this note as an argument") {
        json!({"thesis": "t", "blocks": [{"id": 0, "question": "the question", "claim": "c",
               "qualifiers": [], "kind": "framing", "names": []}]})
    } else if prompt.starts_with("You help a librarian") {
        if queried {
            json!({"queries": [{"block": 0, "q": ["a", "b", FIRST]}]})
        } else {
            json!({"queries": []})
        }
    } else if prompt.starts_with("You are reading passages") {
        let listed: Vec<serde_json::Value> = (1..)
            .zip(numbers(prompt))
            .filter_map(|(p, n)| match n {
                100 | 200 | 201 | 202 | 108 | 309 | 110 | 210 | 111 | 112 => {
                    Some(json!({"p": p, "speaks": true, "says": "s", "quote": paragraph(n)}))
                }
                102 => Some(
                    json!({"p": p, "speaks": true, "says": "s", "quote": "words found nowhere"}),
                ),
                101 => Some(json!({"p": p, "speaks": false})),
                _ => None,
            })
            .collect();
        json!({ "passages": listed })
    } else if prompt.contains("independently: you have not been told") {
        match reads(prompt) {
            108 => pointing(second("nuances", "reported"), LIMIT, LIMITED),
            309 => pointing(second("answers_otherwise", "author"), LIMIT, LIMITED),
            111 => second("answers_otherwise", "author"),
            _ => second("supports", "author"),
        }
    } else if prompt.starts_with("A writer's note, one step of it") {
        match reads(prompt) {
            n @ 100 => related("supports", "author", 3, n),
            n @ (201 | 108) => pointing(related("nuances", "reported", 2, n), LIMIT, LIMITED),
            n @ 202 => related("supports", "author", 1, n),
            n @ (309 | 111) => {
                pointing(related("answers_otherwise", "author", 3, n), LIMIT, LIMITED)
            }
            n @ 110 => pointing(
                related("nuances", "author", 3, n),
                LIMIT,
                "words the step never says",
            ),
            n @ 210 => related("tests_edge", "author", 3, n),
            n @ 112 => related("supports", "narrator", 5, n),
            _ => json!({"speaks": false}),
        }
    } else if prompt.starts_with("A librarian wrote a short note") {
        json!({"consider": [], "why": ["It bears."], "struck": 0})
    } else {
        panic!("a prompt the fake does not know: {prompt}")
    }
}

/// An OpenAI-shaped chat endpoint on loopback answering [`answer`], and the
/// screen calls it was asked. A screen call listing passage `fail` is
/// refused.
async fn fake_endpoint(
    fail: Option<u32>,
    queried: bool,
) -> (
    std::net::SocketAddr,
    std::sync::Arc<std::sync::atomic::AtomicUsize>,
) {
    use axum::routing::post;
    let screens = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = screens.clone();
    let route = post(move |axum::Json(body): axum::Json<serde_json::Value>| {
        let counted = counted.clone();
        async move {
            let prompt = body["messages"]
                .as_array()
                .and_then(|m| m.last())
                .and_then(|m| m["content"].as_str())
                .unwrap_or_default()
                .to_string();
            if prompt.starts_with("You are reading passages") {
                counted.fetch_add(1, Ordering::Relaxed);
                if fail.is_some_and(|n| numbers(&prompt).contains(&n)) {
                    return Err(axum::http::StatusCode::BAD_REQUEST);
                }
            }
            let content = format!("```json\n{}\n```", answer(&prompt, queried));
            Ok(axum::Json(serde_json::json!({
                "choices": [{"message": {"content": content}, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": 1, "completion_tokens": 1},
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
    (addr, screens)
}

/// The note the step is.
fn note() -> String {
    format!("## H\n\n{FIRST} {SECOND} Too short.\n")
}

/// The consult of the one step, against a fake endpoint refusing the screen
/// call that lists `fail`, its queries call giving the step none unless
/// `queried`: what it found, and the screen calls made.
async fn consulted(fail: Option<u32>, trace: bool) -> (Consulted, usize) {
    consulted_queried(fail, trace, true).await
}

async fn consulted_queried(fail: Option<u32>, trace: bool, queried: bool) -> (Consulted, usize) {
    use oicp_client::zai::Endpoint;
    let (addr, screens) = fake_endpoint(fail, queried).await;
    let store = tempfile::tempdir().unwrap();
    let zai = |model: &str| {
        let endpoint = Endpoint {
            url: format!("http://{addr}/v1/chat/completions"),
            model: model.into(),
            max_concurrency: 4,
            isaura: None,
        };
        Zai::at(
            endpoint,
            &store.path().join(format!("{model}.jsonl")),
            Some("k".into()),
        )
        .unwrap()
    };
    let (cheap, reader, second) = (zai("cheap"), zai("reader"), zai("second"));
    let models = Models {
        cheap: &cheap,
        reader: &reader,
        second: &second,
        in_flight: 2,
    };
    let note = note();
    let steps = steps(&note, (0, note.chars().count()));
    assert_eq!(steps.len(), 1);
    let asked = Asked {
        keep_cite: 1,
        trace,
        ..Asked::default()
    };
    let got = consult(
        &host::Host::default(),
        &models,
        &Numbered::new(),
        "- d",
        &HashMap::new(),
        &steps,
        asked,
    )
    .await
    .unwrap();
    (got, screens.load(Ordering::Relaxed))
}

/// Each traced passage's number, in order.
fn traced_numbers(row: &StepRead) -> Vec<u32> {
    row.passages
        .iter()
        .map(|p| p.text.trim()[8..11].parse().unwrap())
        .collect()
}

/// The stage each passage should reach, given the screen calls that
/// answered; `over_cap` beyond the cap.
fn stages_wanted(order: &[u32], refused: Option<u32>) -> Vec<Stage> {
    let refused_chunk = refused.map(|n| order.iter().position(|&m| m == n).unwrap() / SCREEN);
    order
        .iter()
        .enumerate()
        .map(|(at, n)| {
            if at >= PER_STEP {
                return Stage::OverCap;
            }
            if Some(at / SCREEN) == refused_chunk {
                return Stage::Read;
            }
            match n {
                100 | 108 | 309 => Stage::Shown,
                102 => Stage::Unquoted,
                200 => Stage::Spoke,
                110 | 210 => Stage::Unevidenced,
                112 => Stage::UnknownStance,
                201 | 111 => Stage::Withheld,
                202 => Stage::Cut,
                _ => Stage::Read,
            }
        })
        .collect()
}

/// Why each passage should not be shown, given the screen calls that
/// answered: `None` for one shown.
fn whys_wanted(order: &[u32], refused: Option<u32>) -> Vec<Option<Why>> {
    let refused_chunk = refused.map(|n| order.iter().position(|&m| m == n).unwrap() / SCREEN);
    order
        .iter()
        .enumerate()
        .map(|(at, n)| {
            if at >= PER_STEP {
                return Some(Why::OverCap);
            }
            if Some(at / SCREEN) == refused_chunk {
                return Some(Why::ScreenFailed);
            }
            match n {
                100 | 108 | 309 => None,
                102 => Some(Why::Unquoted),
                200 => Some(Why::NoRelation),
                110 | 210 => Some(Why::Unevidenced),
                112 => Some(Why::UnknownStance),
                201 | 111 => Some(Why::SecondDisagreed),
                202 => Some(Why::Cut),
                _ => Some(Why::ScreenSaidNo),
            }
        })
        .collect()
}

/// Every passage not shown names the stage that stopped it, and a screen
/// call that failed is told apart from a screen that said no (zoracite
/// c11-fundamentals, research/SYSTEM.md).
#[tokio::test]
async fn the_trace_names_the_stage_that_stopped_each_passage() {
    let order = in_turns();
    for refused in [None, Some(108)] {
        let (got, _) = consulted(refused, true).await;
        let whys: Vec<Option<Why>> = got.trace[0].passages.iter().map(|p| p.why).collect();
        assert_eq!(whys, whys_wanted(&order, refused), "refused {refused:?}");
    }
}

#[tokio::test]
async fn a_step_is_searched_by_its_queries_and_sentences_in_turns_and_screened_eight_at_a_time() {
    let order = in_turns();
    assert_eq!(order.len(), 63, "100 read once");
    let at = |n: u32| order.iter().position(|&m| m == n).unwrap();
    assert_eq!(SCREEN, 8);
    assert_eq!(
        [100, 200, 201, 202, 108, 309, 110, 210, 111, 112].map(|n| at(n) / SCREEN),
        [0, 0, 0, 1, 3, 4, 4, 5, 5, 5],
        "the speakers fall in five of the six screen calls"
    );
    assert_eq!(at(108), 4 * SCREEN - 1, "108 last of its call");

    let (traced, screens) = consulted(None, true).await;
    assert_eq!(screens, 6, "48 passages, screened 8 to a call");
    assert!(traced.unread.is_empty(), "{:?}", traced.unread);
    let mut shown: Vec<_> = traced.found.iter().map(|f| f.range).collect();
    shown.sort_unstable();
    let library = Numbered::new();
    let whole = |n: u32| library.text.whole_sentences(library.at(n));
    assert_eq!(
        shown,
        [whole(100), whole(108), whole(309)],
        "each call's speakers mapped back to their passages"
    );
    assert_eq!(
        (
            traced.withheld,
            traced.unquoted,
            traced.unevidenced,
            traced.unknown_stance
        ),
        (2, 1, 2, 1),
        "withheld 201 and 111, unquoted 102, unevidenced 110 and 210, 112's stance unknown"
    );
    assert_eq!(traced.trace.len(), 1, "one row per step");
    let row = &traced.trace[0];
    assert_eq!(row.kind, "framing");
    assert_eq!(
        row.queries,
        ["a", "b", FIRST, SECOND],
        "the model's queries, then the step's own sentences not among them, the short one never"
    );
    assert_eq!(traced_numbers(row), order, "in turns by rank, each once");
    for (n, p) in order.iter().zip(&row.passages) {
        assert_eq!(p.doc, "d");
        let w = (p.window.start as usize, p.window.end as usize);
        assert_eq!(p.text, library.text.slice(w), "the window's text");
        let (a, b) = library.at(*n);
        assert!(w.0 <= a && b <= w.1, "the window holds its hit");
    }
    let stages: Vec<Stage> = row.passages.iter().map(|p| p.stage).collect();
    assert_eq!(stages, stages_wanted(&order, None));

    let reading = |relation, stance| Some(Reading { relation, stance });
    let supports = reading(Relation::Supports, Stance::Author);
    let nuances = reading(Relation::Nuances, Stance::Reported);
    let p = |n: u32| &row.passages[at(n)];
    let range = |n: u32| {
        let (a, b) = library.at(n);
        Some(oicp_types::consult::Range {
            start: a as u64,
            end: b as u64,
        })
    };
    assert_eq!(
        (p(100).first, p(100).strength, p(100).quote, p(100).second),
        (supports, Some(3), range(100), supports),
        "shown: both readings, agreeing"
    );
    assert_eq!(
        (p(108).first, p(108).second),
        (nuances, nuances),
        "shown from the second call"
    );
    assert_eq!(
        (p(101).first, p(101).quote, p(101).second),
        (None, None, None),
        "read, never spoke"
    );
    assert_eq!((p(102).first, p(102).quote), (None, None), "unquoted");
    assert_eq!(
        (p(200).first, p(200).quote),
        (None, range(200)),
        "spoke: located, its relating did not speak"
    );
    assert_eq!(
        (p(201).first, p(201).second),
        (nuances, supports),
        "withheld: the second reading read it otherwise"
    );
    assert_eq!(
        (p(202).first, p(202).strength, p(202).second),
        (supports, Some(1), None),
        "cut: the weaker cited one, never read a second time"
    );
    // A pushback reading's evidence, where it stands: the passage's words
    // in the stored text, the step's in the writer's document.
    let limit = |n: u32| {
        let a = library.at(n).0 + paragraph(n).find(LIMIT).unwrap();
        Some(oicp_types::consult::Range {
            start: a as u64,
            end: (a + LIMIT.len()) as u64,
        })
    };
    let limited = {
        let a = note().find(LIMITED).unwrap();
        Some(oicp_types::consult::Range {
            start: a as u64,
            end: (a + LIMITED.len()) as u64,
        })
    };
    for n in [201, 108, 309, 111] {
        assert_eq!((p(n).limit, p(n).limited), (limit(n), limited), "{n}");
    }
    assert_eq!(
        (p(110).limit, p(110).limited),
        (limit(110), None),
        "unevidenced: the step's words not found in it"
    );
    assert_eq!(
        (p(210).limit, p(210).limited),
        (None, None),
        "unevidenced: no evidence given"
    );
    assert_eq!(
        (p(111).second, p(111).stage),
        (None, Stage::Withheld),
        "a second reading that pushes back pointing to nothing is no agreement"
    );
    assert_eq!(
        (p(112).first, p(112).strength),
        (None, Some(5)),
        "112's stance unknown: no reading the host stands behind, and no keep slot"
    );

    let (untraced, _) = consulted(None, false).await;
    assert!(untraced.trace.is_empty(), "no trace unasked");
    assert_eq!(
        untraced.found, traced.found,
        "the trace changes nothing read"
    );
    assert_eq!(
        (untraced.withheld, untraced.unquoted),
        (traced.withheld, traced.unquoted)
    );
}

/// The trace carries what every stage saw, enough to replay it: the map's
/// annotation, the heading, the screen's decision, the first reading, the
/// keep rank, the second reading and the words check.
#[tokio::test]
async fn the_trace_carries_what_every_stage_saw() {
    use oicp_types::consult::{KeepTrace, ReadingTrace, ScreenTrace, StepAnnotation, WordsTrace};
    let (traced, _) = consulted(None, true).await;
    let row = &traced.trace[0];
    assert_eq!(row.heading, "H");
    assert_eq!(row.thesis, "t");
    assert_eq!(
        row.annotation,
        Some(StepAnnotation {
            question: "the question".into(),
            claim: "c".into(),
            qualifiers: vec![],
            names: vec![],
        })
    );
    let order = in_turns();
    let at = |n: u32| order.iter().position(|&m| m == n).unwrap();
    let p = |n: u32| &row.passages[at(n)];
    assert_eq!(p(100).title, "d");
    assert!(
        p(100)
            .shown
            .as_deref()
            .is_some_and(|s| s.contains(">>>Passage 100") && s.contains("<<<")),
        "the passage as the reader saw it, the quote between the marks"
    );
    assert_eq!(
        p(100).screen,
        Some(ScreenTrace {
            speaks: true,
            says: "s".into(),
            quote: paragraph(100),
        })
    );
    assert_eq!(
        p(101).screen,
        Some(ScreenTrace {
            speaks: false,
            says: String::new(),
            quote: String::new(),
        })
    );
    assert_eq!(
        p(100).relate,
        Some(ReadingTrace {
            speaks: Some(true),
            relation: "supports".into(),
            stance: "author".into(),
            party: String::new(),
            limit: String::new(),
            limited: String::new(),
            consider: "Have you considered passage 100?".into(),
            why: "It bears.".into(),
            strength: Some(3),
        })
    );
    assert_eq!(
        p(100).keep,
        Some(KeepTrace {
            group: "cited".into(),
            rank: 0,
            kept: true,
        })
    );
    assert_eq!(
        p(202).keep,
        Some(KeepTrace {
            group: "cited".into(),
            rank: 1,
            kept: false,
        })
    );
    assert_eq!(
        p(100).second_reading,
        Some(ReadingTrace {
            speaks: Some(true),
            relation: "supports".into(),
            stance: "author".into(),
            party: String::new(),
            limit: String::new(),
            limited: String::new(),
            consider: String::new(),
            why: String::new(),
            strength: None,
        })
    );
    assert_eq!(
        p(100).words,
        Some(WordsTrace {
            consider: vec![],
            why: vec!["It bears.".into()],
            struck: 0,
        })
    );
    assert!(p(102).relate.is_none(), "its quotation was never related");
    assert!(p(102).shown.is_none(), "its quotation was never found");
    assert_eq!(p(102).screen.as_ref().map(|s| s.speaks), Some(true));
    assert!(p(200).relate.is_some(), "the first reading is kept raw");
    assert!(p(200).keep.is_none(), "it did not speak a relation");
}

/// A screen call that fails leaves its passages unscreened and the step
/// unread, never read as passages that did not speak; the other calls'
/// answers still count.
#[tokio::test]
async fn a_failed_screen_call_leaves_its_passages_unscreened_and_the_others_counted() {
    let (got, screens) = consulted(Some(108), true).await;
    assert_eq!(screens, 6);
    assert!(
        got.unread
            .iter()
            .any(|(_, why)| why.contains("consult-screen")),
        "the step unread, the failed call named: {:?}",
        got.unread
    );
    let library = Numbered::new();
    let whole = |n: u32| library.text.whole_sentences(library.at(n));
    let mut shown: Vec<_> = got.found.iter().map(|f| f.range).collect();
    shown.sort_unstable();
    assert_eq!(shown, [whole(100), whole(309)], "the other calls' speakers");
    let order = in_turns();
    let stages: Vec<Stage> = got.trace[0].passages.iter().map(|p| p.stage).collect();
    assert_eq!(stages, stages_wanted(&order, Some(108)));
}

/// L27: a relation never says a passage backs more than it does. Each
/// reading's questions are asked in order, stopping at the first yes, so a
/// passage that limits the step must meet the limiting questions before
/// the source's, and backing is asked last. Read from the prompts the crate
/// loads, by each question's `-> "<relation>"` marker.
#[test]
fn a_limit_is_asked_before_the_source_and_backing_last_in_both_readings() {
    for (name, prompt) in [
        ("relate_one", &PROMPTS.relate_one),
        ("second", &PROMPTS.second),
    ] {
        let at = |relation: &str| {
            let marker = format!("-> \"{relation}\"");
            assert_eq!(
                prompt.matches(&marker).count(),
                1,
                "{name} names {relation} once"
            );
            prompt.find(&marker).unwrap()
        };
        let source = at("is_source");
        for limit in ["contradicts", "answers_otherwise", "tests_edge", "nuances"] {
            assert!(
                at(limit) < source,
                "{name}: {limit} is asked before is_source"
            );
        }
        assert!(
            ["contradicts", "answers_otherwise", "nuances", "is_source"]
                .iter()
                .all(|r| at(r) < at("supports")),
            "{name}: supports is asked last"
        );
    }
}

/// zoracite c11 (orders/c11-fundamentals, "The board"): `tests_edge` is
/// folded into `nuances`, a limit on a qualifier the step depends on being
/// a nuance. A reading or a record that says it is read as a nuance, never
/// as a relation the host does not know, and the host never sends it; the
/// rev names the five relations it reads.
#[test]
fn tests_edge_is_folded_into_nuances() {
    assert!(READING.contains(&("RELATIONS", 5)));
    assert_eq!(relation("tests_edge"), Some(Relation::Nuances));
    assert_eq!(
        serde_json::from_str::<Relation>("\"tests_edge\"").unwrap(),
        Relation::Nuances
    );
    assert_eq!(
        serde_json::to_string(&Relation::Nuances).unwrap(),
        "\"nuances\""
    );
}

/// PL3: the consulter's identity covers everything the replies depend on.
/// Its `rev` changes when the prompts' bytes change, or any constant
/// reading depends on; and the list holds the ones the search, the read
/// and the keep are made of, at their values.
#[test]
fn the_revision_changes_with_the_prompts_and_with_every_constant_reading_depends_on() {
    let prompts = PROMPTS_JSON.as_bytes();
    let base = revision(prompts, READING);
    assert_eq!(base.len(), 12, "{base}");
    assert!(base.chars().all(|c| c.is_ascii_hexdigit()), "{base}");
    assert_eq!(
        revision(prompts, READING),
        base,
        "the same inputs, the same rev"
    );
    let mut edited = prompts.to_vec();
    edited[prompts.len() / 2] ^= 1;
    assert_ne!(revision(&edited, READING), base, "a prompt's byte");
    for k in 0..READING.len() {
        let mut changed = READING.to_vec();
        changed[k].1 += 1;
        assert_ne!(revision(prompts, &changed), base, "{}", READING[k].0);
    }
    for named in [
        ("TOP", TOP),
        ("PER_STEP", PER_STEP),
        ("SCREEN", SCREEN),
        ("SENTENCE_WORDS", SENTENCE_WORDS),
        ("WINDOW_CAP", WINDOW_CAP),
        ("CONTEXT", CONTEXT),
        ("KEEP_FACE", KEEP_FACE),
        ("KEEP_CITE", KEEP_CITE),
    ] {
        assert!(READING.contains(&named), "{named:?} is listed at its value");
    }
}

/// A prose step the map gave no queries is still searched, by its own
/// sentences (zoracite c11: a paragraph of 11 steps, none queried, was
/// silent over 31 bearing passages).
#[tokio::test]
async fn a_step_the_map_gave_no_queries_is_searched_by_its_own_sentences() {
    let (got, screens) = consulted_queried(None, true, false).await;
    let row = &got.trace[0];
    assert_eq!(row.queries, [FIRST, SECOND], "its own sentences alone");
    assert_eq!(row.kind, "framing");
    let runs: Vec<Vec<u32>> = [FIRST, SECOND].map(run).into();
    let mut order: Vec<u32> = Vec::new();
    for rank in 0..16 {
        for n in runs.iter().filter_map(|r| r.get(rank)) {
            if !order.contains(n) {
                order.push(*n);
            }
        }
    }
    assert_eq!(traced_numbers(row), order, "their hits, in turns");
    assert_eq!(screens, order.len().div_ceil(SCREEN), "and screened");
    assert!(!got.found.is_empty(), "the library speaks for it");
}

/// A pushback reading carries its evidence: both readings' reply shape
/// (the prompt's last line) asks for `limit` and `limited`, the words the
/// code then finds verbatim. Read from the prompts the crate loads.
#[test]
fn both_readings_ask_a_pushback_for_its_evidence() {
    for (name, prompt) in [
        ("relate_one", &PROMPTS.relate_one),
        ("second", &PROMPTS.second),
    ] {
        let shape = prompt.trim_end().lines().last().unwrap();
        for key in ["\"limit\": ", "\"limited\": "] {
            assert_eq!(
                shape.matches(key).count(),
                1,
                "{name}'s reply shape: {shape}"
            );
        }
    }
}
