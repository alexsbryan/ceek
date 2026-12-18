// SPDX-License-Identifier: AGPL-3.0-or-later
//! Window reads in flight (`runner::phase1_chapter`): reading several
//! chapters at once writes, byte for byte, what reading one at a time
//! writes: the answer store, the checkpoint and the run's chapters, each in
//! chapter order, a failed chapter reported as before.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use super::{input_chapter, policies, reader_runner, row};
use crate::enrichment::asker::{answering, Asker};
use crate::enrichment::pipeline::types::{ChapterInput, ChatPrompt};
use crate::enrichment::pipeline::ChapterSelection;
use crate::types::EmbedFn;
use crate::InferenceFn;

/// Chapters read in each run, and the one whose answer does not parse.
const CHAPTERS: u64 = 6;
const UNPARSEABLE: u64 = 3;

fn statement(n: u64) -> String {
    format!("Issue {n} was closed by pull request #{}.", 1000 + n)
}

fn chapter(n: u64) -> ChapterInput {
    let mut c = input_chapter(&[row(n, &format!("doc-{n}"), &statement(n), "{}")]);
    c.chapter_id = format!("sec_{n}");
    c
}

/// A model that answers chapter `n`'s window with its membership claim,
/// slower the earlier the chapter (so reads in flight finish out of chapter
/// order), and counts the most calls it held at once.
fn model() -> (InferenceFn, Arc<AtomicUsize>) {
    let now = Arc::new(AtomicUsize::new(0));
    let most = Arc::new(AtomicUsize::new(0));
    let (n_now, n_most) = (Arc::clone(&now), Arc::clone(&most));
    let chat: InferenceFn = Arc::new(move |p: &ChatPrompt, _| {
        let n = (1..=CHAPTERS)
            .find(|n| p.user.contains(&statement(*n)))
            .expect("every window holds one chapter's statement");
        let answer = if n == UNPARSEABLE {
            "no json here".to_string()
        } else {
            json!({
                "particulars": [{"ref": "p1", "type": "case", "name": format!("issue {n}"),
                    "fields": {"number": {"value": n.to_string(), "quote": format!("Issue {n}")}}}],
                "claims": [{"kind": "membership", "about": "p1", "document": "d1",
                    "quote": statement(n), "fields": {}}]
            })
            .to_string()
        };
        let (now, most) = (Arc::clone(&n_now), Arc::clone(&n_most));
        Box::pin(async move {
            let held = now.fetch_add(1, Ordering::SeqCst) + 1;
            most.fetch_max(held, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(30 * (CHAPTERS + 1 - n))).await;
            now.fetch_sub(1, Ordering::SeqCst);
            Ok(answer)
        })
    });
    (chat, most)
}

/// What one run at `in_flight` wrote: its answer store, its checkpoint and
/// its chapters and failures as the run file holds them; and the most
/// calls it had in flight.
async fn run(root: &Path, in_flight: usize) -> (String, String, String, usize) {
    run_with(root, in_flight, model()).await
}

/// [`run`] with a given model and the count it keeps.
async fn run_with(
    root: &Path,
    in_flight: usize,
    (chat, most): (InferenceFn, Arc<AtomicUsize>),
) -> (String, String, String, usize) {
    let embed: EmbedFn = Arc::new(|_| panic!("a window read embeds nothing"));
    let (_, asked) = answering(
        Asker::Daemon,
        &root.join("enrichment"),
        Arc::new(|_, _| "mock-model".to_string()),
        Arc::new(|_| None),
        embed,
        chat,
    )
    .unwrap();
    let checkpoint = root.join("runs").join("_phase1_checkpoint.jsonl");
    let runner = reader_runner(root, &policies(), asked, false)
        .with_checkpoint_path(&checkpoint)
        .with_in_flight(in_flight);
    let chapters: Vec<ChapterInput> = (1..=CHAPTERS).map(chapter).collect();
    let result = runner
        .phase_1_extract_questions(&chapters, &ChapterSelection::Full, |_| {})
        .await
        .unwrap();
    let read = |p: &Path| std::fs::read_to_string(p).unwrap();
    let output =
        serde_json::to_string(&(&result.output.questions_by_chapter, &result.output.failures))
            .unwrap();
    (
        read(&root.join("enrichment").join("answers.jsonl")),
        read(&checkpoint),
        output,
        most.load(Ordering::SeqCst),
    )
}

#[tokio::test]
async fn window_reads_in_flight_write_the_bytes_one_at_a_time_writes() {
    let (one, eight) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (answers_1, checkpoint_1, output_1, most_1) = run(one.path(), 1).await;
    let (answers_8, checkpoint_8, output_8, most_8) = run(eight.path(), 8).await;
    assert_eq!(most_1, 1, "one in flight reads one window at a time");
    assert!(most_8 > 1, "eight in flight read windows at once: {most_8}");

    assert_eq!(answers_1.lines().count() as u64, CHAPTERS);
    assert_eq!(answers_8, answers_1, "the answer store, in chapter order");
    assert_eq!(
        checkpoint_8, checkpoint_1,
        "the checkpoint, in chapter order"
    );
    assert_eq!(output_8, output_1, "the run's chapters and failures");

    let order: Vec<String> = checkpoint_8
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()["chapter_id"].to_string())
        .collect();
    let expected: Vec<String> = (1..=CHAPTERS).map(|n| format!("\"sec_{n}\"")).collect();
    assert_eq!(order, expected);
    // The chapter whose answer did not parse is a failure, reported as one.
    let failed: serde_json::Value = serde_json::from_str(&output_8).unwrap();
    assert_eq!(failed[1].as_array().unwrap().len(), 1, "{output_8}");
    assert_eq!(failed[1][0]["chapter_id"], format!("sec_{UNPARSEABLE}"));
}

#[test]
fn the_in_flight_count_is_a_positive_count_or_the_default() {
    use crate::enrichment::pipeline::runner::phase1_chapter_in_flight_from as from;
    use crate::enrichment::pipeline::WINDOW_IN_FLIGHT;
    assert_eq!(WINDOW_IN_FLIGHT, 8);
    assert_eq!(from(None), 8);
    assert_eq!(from(Some("3")), 3);
    assert_eq!(from(Some(" 1 ")), 1);
    assert_eq!(from(Some("0")), 8);
    assert_eq!(from(Some("eight")), 8);
}

/// A model whose first chapter answers slowly (400 ms against 10 ms) and
/// that counts the calls started while that first call is still open.
fn slow_first() -> (InferenceFn, Arc<AtomicUsize>) {
    let first_open = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let started = Arc::new(AtomicUsize::new(0));
    let (open, count) = (Arc::clone(&first_open), Arc::clone(&started));
    let chat: InferenceFn = Arc::new(move |p: &ChatPrompt, _| {
        let n = (1..=CHAPTERS)
            .find(|n| p.user.contains(&statement(*n)))
            .expect("every window holds one chapter's statement");
        let answer = json!({
            "particulars": [{"ref": "p1", "type": "case", "name": format!("issue {n}"),
                "fields": {"number": {"value": n.to_string(), "quote": format!("Issue {n}")}}}],
            "claims": [{"kind": "membership", "about": "p1", "document": "d1",
                "quote": statement(n), "fields": {}}]
        })
        .to_string();
        let (open, count) = (Arc::clone(&open), Arc::clone(&count));
        Box::pin(async move {
            if n == 1 {
                open.store(true, Ordering::SeqCst);
                count.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(400)).await;
                open.store(false, Ordering::SeqCst);
            } else {
                if open.load(Ordering::SeqCst) {
                    count.fetch_add(1, Ordering::SeqCst);
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Ok(answer)
        })
    });
    (chat, started)
}

/// One slow read holds back only the hand-back, not the reads after it: at
/// two in flight, every chapter's read starts while the slow first one is
/// still open, and the checkpoint is still in chapter order. (With an
/// ordered buffer a finished read kept its slot until the slow one
/// finished: two calls in all while it was open.)
#[tokio::test]
async fn a_slow_read_does_not_hold_the_reads_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let (_, checkpoint, _, started) = run_with(dir.path(), 2, slow_first()).await;
    assert_eq!(
        started as u64, CHAPTERS,
        "every read starts while the slow first one is open"
    );
    let order: Vec<String> = checkpoint
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()["chapter_id"].to_string())
        .collect();
    let expected: Vec<String> = (1..=CHAPTERS).map(|n| format!("\"sec_{n}\"")).collect();
    assert_eq!(order, expected);
}
