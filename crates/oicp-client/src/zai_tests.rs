// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

/// The keys `backend.py`'s `_key` gives these two bodies (zoracite
/// `explorations/proof-distill`, printed by `python3 -c` over
/// `B._key(body)`): a reasoned read whose text holds curly quotes, a
/// dash, a tab, a control character and an accent, and a letter.
#[test]
fn a_request_is_keyed_as_the_exploration_keys_it() {
    let read = body(
        "You are a careful reader.",
        "SOURCE:\nA \u{201c}quoted\u{201d} line\u{2014}\twith a tab\u{1} and \u{e9}.\n",
        true,
        32768,
    );
    assert_eq!(
        python_json(&read),
        "{\"max_tokens\": 32768, \"messages\": [{\"content\": \"You are a careful reader.\", \"role\": \"system\"}, \
         {\"content\": \"SOURCE:\\nA \u{201c}quoted\u{201d} line\u{2014}\\twith a tab\\u0001 and \u{e9}.\\n\", \"role\": \"user\"}], \
         \"model\": \"glm-5.3-flash\", \"temperature\": 0, \"thinking\": {\"type\": \"enabled\"}}"
    );
    assert_eq!(
        key(&read),
        "af591471266cee246d8bfbfb6718b70bcb0f975227a1cb20229e32ee6e7334f7"
    );
    let letter = body(
        "You are a careful reader.",
        "PASSAGE:\nx\n\nQ?\nA: yes\nB: no\nAnswer with one letter: A, B.",
        false,
        64,
    );
    assert_eq!(
        key(&letter),
        "0380dbd4f40a9a2ecd9eef0377c6a54fc0d6728c77d9dfb6d5a128ab03da3701"
    );
}

/// A replay answers what it holds and refuses the rest by name, sending
/// nothing.
#[tokio::test]
async fn a_replay_answers_from_its_store_and_refuses_what_it_never_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("answers.jsonl");
    let asked = body("S", "U", false, 300);
    let line = Answer {
        key: key(&asked),
        port: "chat".into(),
        phase: Some("verify".into()),
        model: Some(MODEL.into()),
        answer: json!({"content": "{\"n\": 3}", "stop_type": "stop", "latency_s": 1.5}),
    };
    std::fs::write(&store, serde_json::to_string(&line).unwrap() + "\n").unwrap();
    let zai = Zai::replay(&store).unwrap();
    let r = zai.generate("verify", "S", "U", false, 300).await.unwrap();
    assert_eq!(r.content, "{\"n\": 3}");
    assert_eq!(r.latency_s, 1.5);
    assert!(!r.fresh);
    let refused = zai
        .generate("verify", "S", "U changed", false, 300)
        .await
        .unwrap_err();
    assert!(refused.contains("no answer recorded"), "{refused}");
    assert_eq!(zai.counts(), (0, 1));
}

/// A replay of a store that is not there is refused at open, never an
/// empty store.
#[test]
fn a_replay_needs_its_store() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("none.jsonl");
    assert!(Zai::replay(&missing).is_err());
}

// ------------------------------------------- one call for N askers (rc1-cancel)

/// What the stub endpoint does with a request, by its reply budget and how
/// many of that budget it has seen before.
#[derive(Debug, Clone, Copy)]
enum Then {
    /// Hold the request until its client goes.
    Hold,
    /// Answer after this long, unless the client goes first.
    Answer(Duration),
    /// Refuse it, 503.
    Refuse,
}

/// What the stub saw: each request's reply budget, what became of it, and
/// when.
#[derive(Clone, Default)]
struct Seen(Arc<Mutex<Vec<(u32, &'static str, Instant)>>>);

impl Seen {
    fn push(&self, budget: u32, event: &'static str) {
        self.0.lock().unwrap().push((budget, event, Instant::now()));
    }
    fn count(&self, budget: u32, event: &str) -> usize {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|(b, e, _)| *b == budget && *e == event)
            .count()
    }
    fn at(&self, budget: u32, event: &str) -> Option<Instant> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .find(|(b, e, _)| *b == budget && *e == event)
            .map(|(_, _, t)| *t)
    }
    /// Waits up to `within` for `event` on `budget`.
    async fn awaits(&self, budget: u32, event: &str, within: Duration) -> bool {
        let until = Instant::now() + within;
        while Instant::now() < until {
            if self.count(budget, event) > 0 {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    }
}

/// A chat completions endpoint on loopback, over raw TCP so a client that
/// goes is seen as the socket's end: each request read whole, then held,
/// answered or refused as `then` says.
async fn stub(then: fn(u32, usize) -> Then) -> (String, Seen) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "http://{}/v1/chat/completions",
        listener.local_addr().unwrap()
    );
    let seen = Seen::default();
    let log = seen.clone();
    let asked: Arc<Mutex<HashMap<u32, usize>>> = Arc::default();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let (log, asked) = (log.clone(), asked.clone());
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let body_at = loop {
                    let n = socket.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break i + 4;
                    }
                };
                let head = String::from_utf8_lossy(&buf[..body_at]).to_lowercase();
                let length: usize = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(0);
                while buf.len() < body_at + length {
                    let n = socket.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                let body: Value = serde_json::from_slice(&buf[body_at..body_at + length]).unwrap();
                let budget = u32::try_from(body["max_tokens"].as_u64().unwrap()).unwrap();
                let before = {
                    let mut asked = asked.lock().unwrap();
                    let n = asked.entry(budget).or_default();
                    *n += 1;
                    *n - 1
                };
                log.push(budget, "arrived");
                let respond = |status: &str, body: String| {
                    format!(
                        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\n\
                         content-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    )
                };
                let content = format!("{{\"budget\": {budget}}}");
                let answer = respond(
                    "200 OK",
                    json!({"choices": [{"message": {"content": content}, "finish_reason": "stop"}],
                        "usage": {"prompt_tokens": 3, "completion_tokens": 5}})
                    .to_string(),
                );
                match then(budget, before) {
                    Then::Refuse => {
                        let refused = respond("503 Service Unavailable", "{}".into());
                        let _ = socket.write_all(refused.as_bytes()).await;
                        log.push(budget, "refused");
                    }
                    Then::Hold => {
                        let _ = socket.read(&mut chunk).await;
                        log.push(budget, "gone");
                    }
                    Then::Answer(after) => {
                        tokio::select! {
                            () = tokio::time::sleep(after) => {
                                let _ = socket.write_all(answer.as_bytes()).await;
                                log.push(budget, "answered");
                            }
                            _ = socket.read(&mut chunk) => log.push(budget, "gone"),
                        }
                    }
                }
            });
        }
    });
    (url, seen)
}

fn live_at(url: &str, store: &Path, permits: usize) -> Zai {
    let endpoint = Endpoint {
        url: url.into(),
        model: "stub".into(),
        max_concurrency: permits,
        isaura: None,
    };
    Zai::at(endpoint, store, Some("k".into())).unwrap()
}

/// Identical requests in flight together are one call: the endpoint is asked
/// once, every asker gets the one answer, and the store keeps it once.
#[tokio::test]
async fn identical_requests_in_flight_are_one_call_and_every_asker_gets_its_answer() {
    let (url, seen) = stub(|_, _| Then::Answer(Duration::from_millis(200))).await;
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("answers.jsonl");
    let zai = live_at(&url, &store, 4);
    let ask = || zai.generate("bearing", "", "the same reading", true, 7);
    let (a, b, c) = tokio::join!(ask(), ask(), ask());
    let (a, b, c) = (a.unwrap(), b.unwrap(), c.unwrap());
    assert_eq!(seen.count(7, "arrived"), 1, "one call for three askers");
    assert_eq!((&a.content, &b.content), (&c.content, &c.content));
    assert_eq!(a.tokens_out, Some(5));
    assert_eq!(zai.counts(), (1, 0), "made once");
    assert_eq!(zai.in_flight(), 0, "landed");
    let lines = std::fs::read_to_string(&store).unwrap();
    assert_eq!(lines.lines().count(), 1, "kept once");
    let again = zai
        .generate("bearing", "", "the same reading", true, 7)
        .await
        .unwrap();
    assert!(!again.fresh, "after it landed, the store answers");
    assert_eq!(seen.count(7, "arrived"), 1);
}

/// A call no asker waits on any more is dropped: its connection closes when
/// the last asker goes, never before, and nothing is kept.
#[tokio::test]
async fn a_call_is_dropped_with_its_last_asker_and_its_connection_closed() {
    let (url, seen) = stub(|_, _| Then::Hold).await;
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("answers.jsonl");
    let zai = live_at(&url, &store, 4);
    let ask = |wait: u64| {
        tokio::time::timeout(
            Duration::from_millis(wait),
            zai.generate("step", "", "a reading held", true, 9),
        )
    };
    let first = async {
        assert!(ask(150).await.is_err(), "the first asker goes at 150 ms");
        Instant::now()
    };
    let second = async {
        assert!(ask(600).await.is_err(), "the second goes at 600 ms");
        Instant::now()
    };
    let (first_left, second_left) = tokio::join!(first, second);
    assert!(
        seen.awaits(9, "gone", Duration::from_secs(3)).await,
        "the call's connection closed"
    );
    assert_eq!(seen.count(9, "arrived"), 1, "one call for both");
    let gone = seen.at(9, "gone").unwrap();
    assert!(
        gone > first_left + Duration::from_millis(200),
        "the call outlived its first asker while the second waited"
    );
    assert!(
        gone >= second_left,
        "and went with the last ({:?} before it)",
        second_left.saturating_duration_since(gone)
    );
    assert_eq!(zai.in_flight(), 0);
    assert_eq!(zai.counts(), (0, 0), "nothing made");
    assert!(std::fs::read_to_string(&store)
        .unwrap_or_default()
        .is_empty());
}

/// A refused call gives its permit back while it waits to ask again: with
/// one permit, a second call asked during the first's back-off (at least
/// 500 ms here) is answered in its own time, not after the wait.
#[tokio::test]
async fn a_back_off_gives_its_permit_back_while_it_waits() {
    let (url, seen) = stub(|budget, before| match (budget, before) {
        (1, 0) => Then::Refuse,
        _ => Then::Answer(Duration::from_millis(20)),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let zai =
        live_at(&url, &dir.path().join("answers.jsonl"), 1).backoff(Duration::from_millis(1000));
    let refused_first = async {
        zai.generate("map", "", "refused once", false, 1)
            .await
            .unwrap();
    };
    let asked_after = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let asked = Instant::now();
        zai.generate("map", "", "asked meanwhile", false, 2)
            .await
            .unwrap();
        asked.elapsed()
    };
    let ((), took) = tokio::join!(refused_first, asked_after);
    assert_eq!(seen.count(1, "refused"), 1);
    assert_eq!(seen.count(1, "answered"), 1, "asked again after its wait");
    assert!(
        took < Duration::from_millis(300),
        "the second call took {took:?}: it waited out the first's back-off"
    );
    assert!(
        seen.at(2, "answered")
            < seen
                .0
                .lock()
                .unwrap()
                .iter()
                .filter(|(b, e, _)| *b == 1 && *e == "arrived")
                .nth(1)
                .map(|(_, _, t)| *t),
        "answered before the first was asked again"
    );
    assert_eq!(zai.counts(), (2, 0));
}
