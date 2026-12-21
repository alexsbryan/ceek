// SPDX-License-Identifier: AGPL-3.0-or-later
//! A consult's work and its client (zoracite orders/rc1-root-causes, row
//! rc1-cancel; RCA-latency remedy 1 and its E1), end to end over a real
//! socket: the harbour library of `oicp_consult_e2e`, its endpoints a stub on
//! loopback that answers each request with what the recorded run got for it
//! (`fixtures/consult/`), after a delay, or holds it until its client goes.
//!
//! - A client that leaves takes its consult with it: every model call the
//!   consult had in flight is dropped, its connection closed, and none is
//!   asked after (E1, kept as the regression test; RCA-latency §3).
//! - An identical consult while one is running joins it: one consult, and a
//!   client that leaves does not end it while another waits on it.
//! - After a cancel, a re-ask resumes from the answer store: what the first
//!   attempt's calls answered is never asked again.
//!
//! The stores start empty and the endpoints are live, so every call reaches
//! the stub; the stub keys each request as the store does
//! ([`oicp_client::zai::key`]), so the recorded answers are the ones the
//! recorded run got.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ceek_serve::consult::host::Host;
use ceek_serve::routes_oicp_verify::consult_route::Consulting;
use ceek_serve::server::client_router;
use oicp_client::zai::{Endpoint, Zai};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::oicp_consult_e2e::{harbour_at, CORPUS, NOTE};

/// What the stub does with a request: answer it after this long, answer it
/// once the test has opened the stub ([`Seen::open`]), or hold it until its
/// client goes.
#[derive(Debug, Clone, Copy)]
enum Then {
    Answer(Duration),
    Opened,
    Hold,
}

/// What the stub saw: each request's store key, what became of it, and when;
/// and whether the test has opened it.
#[derive(Clone, Default)]
struct Seen(
    Arc<Mutex<Vec<(String, &'static str, Instant)>>>,
    Arc<AtomicBool>,
);

impl Seen {
    /// Opens the stub: the requests [`Then::Opened`] has kept are answered,
    /// and every one after them as it arrives.
    fn open(&self) {
        self.1.store(true, Ordering::SeqCst);
    }
    /// Returns once the stub is open.
    async fn opened(&self) {
        while !self.1.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
    fn push(&self, key: &str, event: &'static str) {
        self.0
            .lock()
            .unwrap()
            .push((key.to_string(), event, Instant::now()));
    }
    fn events(&self) -> Vec<(String, &'static str, Instant)> {
        self.0.lock().unwrap().clone()
    }
    fn keys(&self, event: &str) -> Vec<String> {
        self.events()
            .into_iter()
            .filter(|(_, e, _)| *e == event)
            .map(|(k, _, _)| k)
            .collect()
    }
    /// Waits up to `within` until every request that arrived has ended.
    async fn settled(&self, within: Duration) -> bool {
        let until = Instant::now() + within;
        loop {
            let arrived = self.keys("arrived").len();
            let ended = self.keys("answered").len() + self.keys("gone").len();
            if arrived == ended {
                return true;
            }
            if Instant::now() > until {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

/// The recorded run's answers, by store key.
fn recorded() -> HashMap<String, Value> {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/consult");
    let mut out = HashMap::new();
    for role in ["cheap", "reader"] {
        for line in std::fs::read_to_string(dir.join(format!("{role}.jsonl")))
            .unwrap()
            .lines()
        {
            let a: Value = serde_json::from_str(line).unwrap();
            out.insert(a["key"].as_str().unwrap().to_string(), a["answer"].clone());
        }
    }
    out
}

/// The store keys of the requests the recorded run made in `phase`.
fn recorded_in(phase: &str) -> Vec<String> {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/consult");
    let mut out = Vec::new();
    for role in ["cheap", "reader"] {
        for line in std::fs::read_to_string(dir.join(format!("{role}.jsonl")))
            .unwrap()
            .lines()
        {
            let a: Value = serde_json::from_str(line).unwrap();
            if a["phase"] == phase {
                out.push(a["key"].as_str().unwrap().to_string());
            }
        }
    }
    out
}

/// A chat completions endpoint on loopback, over raw TCP so a client that
/// goes is seen as its socket's end. `then` says, by a request's key and
/// whether the cheap model is named, what to do with it.
async fn stub(then: fn(bool) -> Then) -> (String, Seen) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "http://{}/v1/chat/completions",
        listener.local_addr().unwrap()
    );
    let seen = Seen::default();
    let log = seen.clone();
    let answers = Arc::new(recorded());
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let (log, answers) = (log.clone(), answers.clone());
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 8192];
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
                let key = oicp_client::zai::key(&body);
                log.push(&key, "arrived");
                let a = answers
                    .get(&key)
                    .cloned()
                    .unwrap_or(json!({"content": "{}"}));
                let reply = json!({
                    "choices": [{"message": {"content": a["content"]},
                        "finish_reason": a.get("stop_type").cloned().unwrap_or(json!("stop"))}],
                    "usage": {"prompt_tokens": a.get("tokens_prompt").cloned().unwrap_or(json!(1)),
                        "completion_tokens": a.get("tokens_predicted").cloned().unwrap_or(json!(1))},
                })
                .to_string();
                let response = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\
                     content-length: {}\r\nconnection: close\r\n\r\n{reply}",
                    reply.len()
                );
                let cheap = body["model"] == oicp_client::zai::MODEL;
                if !cheap {
                    log.push(&key, "reader");
                }
                match then(cheap) {
                    Then::Hold => {
                        let _ = socket.read(&mut chunk).await;
                        log.push(&key, "gone");
                    }
                    Then::Answer(after) => {
                        tokio::select! {
                            () = tokio::time::sleep(after) => {
                                let _ = socket.write_all(response.as_bytes()).await;
                                log.push(&key, "answered");
                            }
                            _ = socket.read(&mut chunk) => log.push(&key, "gone"),
                        }
                    }
                    Then::Opened => {
                        tokio::select! {
                            () = log.opened() => {
                                let _ = socket.write_all(response.as_bytes()).await;
                                log.push(&key, "answered");
                            }
                            _ = socket.read(&mut chunk) => log.push(&key, "gone"),
                        }
                    }
                }
            });
        }
    });
    (url, seen)
}

/// The request keys the answer stores in `dir` hold, once no line has been
/// added for 200 ms (a store write can trail the stub's own event), within 3 s.
async fn stored(dir: &std::path::Path) -> Vec<String> {
    let read = || {
        let mut keys = Vec::new();
        for role in ["cheap", "reader"] {
            let text =
                std::fs::read_to_string(dir.join(format!("{role}.jsonl"))).unwrap_or_default();
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                let v: Value = serde_json::from_str(line).unwrap();
                keys.push(v["key"].as_str().unwrap().to_string());
            }
        }
        keys
    };
    let until = Instant::now() + Duration::from_secs(3);
    let mut last = read();
    loop {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let now = read();
        if now == last || Instant::now() > until {
            return now;
        }
        last = now;
    }
}

/// The harbour consult's endpoints, live, at `url`, their stores empty in
/// `dir`; named as the recorded run named them, so its keys are theirs.
fn consulting_at(url: &str, dir: &std::path::Path) -> Consulting {
    let endpoint = |model: &str| Endpoint {
        url: url.into(),
        model: model.into(),
        max_concurrency: 4,
        isaura: None,
    };
    let cheap = Arc::new(
        Zai::at(
            endpoint(oicp_client::zai::MODEL),
            &dir.join("cheap.jsonl"),
            Some("k".into()),
        )
        .unwrap(),
    );
    let reader = Arc::new(
        Zai::at(
            endpoint("deepseek-flash"),
            &dir.join("reader.jsonl"),
            Some("k".into()),
        )
        .unwrap(),
    );
    Consulting {
        cheap: cheap.clone(),
        reader,
        second: cheap,
        in_flight: ceek_serve::consult::IN_FLIGHT,
        host: Host::default(),
        plan: None,
        loci: Default::default(),
        flights: Default::default(),
    }
}

/// The host on a socket of its own, over the harbour library.
async fn host(c: &Consulting) -> (tempfile::TempDir, SocketAddr) {
    let (tmp, state) = harbour_at(None, Default::default()).await;
    let router = client_router(state).layer(axum::Extension(c.clone()));
    (tmp, ceek_serve::double::spawn_router(router).await)
}

/// Waits until `seen` holds, a test's step for the one before it; fails,
/// naming `what`, if it does not within 30 s.
async fn until(what: &str, seen: impl Fn() -> bool) {
    let by = Instant::now() + Duration::from_secs(30);
    while !seen() {
        assert!(Instant::now() < by, "not within 30 s: {what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// The harbour consult, asked by a client that waits `wait` for it.
async fn ask(addr: SocketAddr, wait: Duration) -> Result<Value, String> {
    let reply = reqwest::Client::new()
        .post(format!("http://{addr}/oicp/v1/consult"))
        .timeout(wait)
        .json(&json!({"text": NOTE, "corpora": [CORPUS]}))
        .send()
        .await
        .map_err(|e| format!("the client left: {e}"))?;
    assert_eq!(reply.status(), 200);
    reply.json().await.map_err(|e| e.to_string())
}

/// E1: a client that leaves takes its consult with it. The cheap model's
/// calls are answered, so the consult reaches the reader; the reader's
/// calls are held. When the client leaves, every call the consult had in
/// flight is dropped, its connection closed, none answered; and no call is
/// asked after it left.
///
/// The client leaves when the consult is seen at rest on the reader, not
/// after a time: when the stub holds every screen the recorded run asked
/// the reader for. The screens are the reader's first calls, and the
/// consult asks nothing more until one of them is answered, so no call is
/// on its way to the stub as the client goes.
///
/// It left on a clock before, 1.5 s after its request was sent. The consult
/// reaches the reader 0.1 s after the request on an idle machine and about
/// 1 s after it beside two cargo builds; with 48 copies of this test running
/// at once it had not reached it in 1.5 s in 92 of 96 (macOS, a debug build,
/// 2026-12-20), so no reader call was in flight to be dropped: "in flight
/// together when it left: 0".
#[tokio::test]
async fn a_consult_whose_client_leaves_is_dropped_with_every_model_call_it_made() {
    let (url, seen) = stub(|cheap| {
        if cheap {
            Then::Answer(Duration::ZERO)
        } else {
            Then::Hold
        }
    })
    .await;
    let stores = tempfile::tempdir().unwrap();
    let c = consulting_at(&url, stores.path());
    let (_tmp, addr) = host(&c).await;
    let screens = recorded_in("consult-screen");
    assert!(
        screens.len() >= 2,
        "the recorded run screened for the reader"
    );
    let asks = tokio::spawn(ask(addr, Duration::from_secs(30)));
    until(
        "the stub holds every screen the recorded run asked for",
        || {
            let held = seen.keys("reader");
            screens.iter().all(|key| held.contains(key))
        },
    )
    .await;
    assert_eq!(c.flights.waiting(), 1, "its one client waits on it");
    assert_eq!(
        c.reader.in_flight(),
        screens.len(),
        "the reader has the screens in flight, and no other call"
    );
    asks.abort();
    let left = asks.await;
    let left_at = Instant::now();
    assert!(
        left.unwrap_err().is_cancelled(),
        "the client left before the consult answered"
    );
    assert!(
        seen.settled(Duration::from_secs(3)).await,
        "every call the consult made ended after its client left: {:?}",
        seen.events().iter().map(|(_, e, _)| *e).collect::<Vec<_>>()
    );
    tokio::time::sleep(Duration::from_millis(500)).await;
    let held: Vec<_> = seen
        .events()
        .into_iter()
        .filter(|(k, e, _)| *e == "gone" && seen.keys("answered").iter().all(|a| a != k))
        .collect();
    assert!(
        held.len() >= 2,
        "the reader's calls were in flight together when it left: {}",
        held.len()
    );
    for (_, _, at) in &held {
        assert!(
            *at + Duration::from_millis(50) >= left_at,
            "a call ended only when its client left"
        );
    }
    let late = seen
        .events()
        .iter()
        .filter(|(_, e, at)| *e == "arrived" && *at > left_at)
        .count();
    assert_eq!(late, 0, "no call was asked after the client left");
    assert_eq!(c.reader.in_flight(), 0, "nothing in flight at the reader");
    assert_eq!(c.reader.counts(), (0, 0), "and nothing it made");
    assert!(c.flights.is_empty(), "the consult is gone");
}

/// An identical consult while one is running joins it: one consult is
/// started for both clients, the one that stays is answered, and the one
/// that leaves takes nothing with it.
///
/// Each step waits to see the one before it, not for a time. The stub
/// answers nothing until the first client has left, so the consult is
/// running, a model call of it in flight, when the second client asks and
/// when the first leaves; the host's count of waiting askers says when the
/// second has joined and when the first is seen to have gone.
///
/// It was timed before: answers after 150 ms, the second client asking at
/// 50 ms, the first leaving 250 ms after its request was sent. Each `ask`
/// builds its client first, and on macOS `reqwest::Client::new()` held the
/// test's one thread for 150 to 240 ms (a debug build, 2026-12-20), so the
/// second's request was sent about as the first's 250 ms ran out. On 5 of
/// 20 runs, and more on a busier machine, it reached the host after the
/// first had left and taken its consult with it, and the host, rightly,
/// started a second: `started() == 2`.
#[tokio::test]
async fn an_identical_consult_joins_the_running_one_and_outlives_a_client_that_leaves() {
    let (url, seen) = stub(|_| Then::Opened).await;
    let stores = tempfile::tempdir().unwrap();
    let c = consulting_at(&url, stores.path());
    let (_tmp, addr) = host(&c).await;
    let leaves = tokio::spawn(ask(addr, Duration::from_secs(30)));
    until(
        "the first client's consult has a model call in flight",
        || c.flights.waiting() == 1 && !seen.keys("arrived").is_empty(),
    )
    .await;
    let stays = tokio::spawn(ask(addr, Duration::from_secs(30)));
    // Its request has reached the host when it waits beside the first, or
    // on a consult of its own; the line after says which.
    until("the second client waits on a consult", || {
        c.flights.waiting() == 2 || c.flights.started() == 2
    })
    .await;
    assert_eq!(c.flights.started(), 1, "the second joined the first's");
    leaves.abort();
    assert!(
        leaves.await.unwrap_err().is_cancelled(),
        "the first client left"
    );
    until("the host sees the first client gone", || {
        c.flights.waiting() < 2
    })
    .await;
    assert_eq!(
        c.flights.waiting(),
        1,
        "its consult stays for the client that waits"
    );
    assert!(
        seen.keys("answered").is_empty(),
        "the consult's calls were in flight when the first client left"
    );
    seen.open();
    let reply = stays.await.unwrap().unwrap();
    assert!(
        !reply["considerations"].as_array().unwrap().is_empty(),
        "the second was answered as the recorded run was: {reply}"
    );
    assert_eq!(c.flights.started(), 1, "one consult for both clients");
    assert!(seen.keys("gone").is_empty(), "no call dropped");
    let arrived = seen.keys("arrived");
    let mut once = arrived.clone();
    once.sort();
    once.dedup();
    assert_eq!(arrived.len(), once.len(), "each request asked once");
    // A consult that differs is its own.
    let other = reqwest::Client::new()
        .post(format!("http://{addr}/oicp/v1/consult"))
        .json(&json!({"text": NOTE, "corpora": [CORPUS], "trace": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(other.status(), 200);
    assert_eq!(
        c.flights.started(),
        2,
        "a request that differs is not joined"
    );
}

/// After a cancel, a re-ask resumes from the answer store: the calls the
/// first attempt's consult got answers to are never asked again; those it
/// had in flight when its client left are asked again, and the re-ask is
/// answered.
#[tokio::test]
async fn a_re_ask_after_a_cancel_resumes_from_the_answer_store() {
    // The cheap model's calls are answered at once; the reader's are held
    // 2 s. The client leaves when the first reader call arrives, so the
    // first attempt has answered calls and one in flight on any machine
    // load. It was cut at 1,050 ms before, which under load either cut
    // between calls (nothing in flight) or as a reply was being written.
    let (url, seen) =
        stub(|cheap| Then::Answer(Duration::from_millis(if cheap { 20 } else { 2000 }))).await;
    let stores = tempfile::tempdir().unwrap();
    let c = consulting_at(&url, stores.path());
    let (_tmp, addr) = host(&c).await;
    let first_ask = tokio::spawn(ask(addr, Duration::from_secs(30)));
    let until = Instant::now() + Duration::from_secs(30);
    while seen.keys("reader").is_empty() {
        assert!(Instant::now() < until, "no reader call within 30 s");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    first_ask.abort();
    assert!(first_ask.await.unwrap_err().is_cancelled());
    assert!(seen.settled(Duration::from_secs(5)).await);
    // "Got an answer" is what the consult's answer stores hold, not what the
    // stub wrote: a reply written as the client leaves can sit in the socket
    // unread and unstored, and asking that call again is right. The stub's
    // `answered` stood in for it, and under load the test failed on exactly
    // that call (the gate at 9618ae62, 2026-11-24; it passed 8 of 8 alone).
    let answered = stored(stores.path()).await;
    let dropped: Vec<String> = seen
        .keys("arrived")
        .into_iter()
        .filter(|k| !answered.contains(k))
        .collect();
    assert!(
        !answered.is_empty() && !dropped.is_empty(),
        "the first attempt left with calls answered ({}) and in flight ({})",
        answered.len(),
        dropped.len()
    );
    let first = seen.events().len();
    let reply = ask(addr, Duration::from_secs(30)).await.unwrap();
    assert!(!reply["considerations"].as_array().unwrap().is_empty());
    let again: Vec<String> = seen.events()[first..]
        .iter()
        .filter(|(_, e, _)| *e == "arrived")
        .map(|(k, _, _)| k.clone())
        .collect();
    for key in &answered {
        assert!(
            !again.contains(key),
            "a call the first attempt got an answer to was asked again"
        );
    }
    for key in &dropped {
        assert!(
            again.contains(key),
            "a call dropped with the first attempt is asked again"
        );
    }
    assert_eq!(c.flights.started(), 2, "the re-ask is a consult of its own");
}

/// The waits the DAG does not need are gone (RCA-latency §1.4, remedy 4):
/// under the facts profile, a passage's S4 reading is asked while the
/// step's S3 reading is still in flight, and S12's passage reading while
/// its step reading is, each call held 200 ms by a paced fake endpoint.
/// The reply is the one the unpaced endpoint gives, fact for fact.
#[tokio::test]
async fn the_step_is_read_beside_its_passages_and_the_second_step_beside_its_passage() {
    use crate::oicp_consult_e2e::{facts_endpoint_paced, fixtures, Paced, CHEAP, READER};
    let ask_at = |after: Duration| async move {
        let log = Paced::default();
        let addr = facts_endpoint_paced(after, log.clone()).await;
        let store = tempfile::tempdir().unwrap();
        for role in ["cheap", "reader"] {
            std::fs::copy(
                fixtures().join(format!("{role}.jsonl")),
                store.path().join(format!("{role}.jsonl")),
            )
            .unwrap();
        }
        let url = format!("http://{addr}/v1/chat/completions");
        let at = |role: &str, (_, model): (&str, &str)| {
            Arc::new(
                Zai::at(
                    Endpoint {
                        url: url.clone(),
                        model: model.into(),
                        max_concurrency: 24,
                        isaura: None,
                    },
                    &store.path().join(format!("{role}.jsonl")),
                    Some("k".into()),
                )
                .unwrap(),
            )
        };
        let cheap = at("cheap", CHEAP);
        let c = Consulting {
            cheap: cheap.clone(),
            reader: at("reader", READER),
            second: cheap,
            in_flight: ceek_serve::consult::IN_FLIGHT,
            host: Host::of("facts", "", "").unwrap(),
            plan: None,
            loci: Default::default(),
            flights: Default::default(),
        };
        let (_tmp, addr) = host(&c).await;
        let reply = reqwest::Client::new()
            .post(format!("http://{addr}/oicp/v1/consult"))
            .json(&json!({"text": NOTE, "corpora": [CORPUS], "facts": true}))
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        let events = log.0.lock().unwrap().clone();
        (reply, events)
    };
    let (paced, events) = ask_at(Duration::from_millis(200)).await;
    let first = |model: &str, reading: &str, event: &str| {
        events
            .iter()
            .filter(|(m, r, e, _)| m == model && *r == reading && *e == event)
            .map(|(_, _, _, t)| *t)
            .min()
    };
    let reader = READER.1;
    let second = CHEAP.1;
    let (s3_answered, s4_asked) = (
        first(reader, "step", "answered").expect("S3 was read"),
        first(reader, "passage", "arrived").expect("S4 was read"),
    );
    assert!(
        s4_asked < s3_answered,
        "S4 was asked {:?} after S3 was answered: it waited for the step",
        s4_asked.saturating_duration_since(s3_answered)
    );
    let (s12_step_answered, s12_passage_asked) = (
        first(second, "step", "answered").expect("S12 read the step"),
        first(second, "passage", "arrived").expect("S12 read a passage"),
    );
    assert!(
        s12_passage_asked < s12_step_answered,
        "S12's passage reading was asked {:?} after its step reading was answered",
        s12_passage_asked.saturating_duration_since(s12_step_answered)
    );
    let (unpaced, _) = ask_at(Duration::ZERO).await;
    let facts = |r: &Value| -> Vec<Value> {
        r["considerations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| json!([x["span"]["start"], x["span"]["end"], x["facts"]]))
            .collect()
    };
    assert!(!facts(&paced).is_empty());
    assert_eq!(
        facts(&paced),
        facts(&unpaced),
        "the same facts, paced or not"
    );
    assert_eq!(paced["withheld"], unpaced["withheld"]);
    assert_eq!(paced["usage"], unpaced["usage"], "the same calls");
}
