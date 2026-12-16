// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;
use crate::consult::{PER_STEP, READING, SENTENCE_WORDS};
use serde_json::json;

fn hit(doc: &str, range: At) -> Candidate {
    Candidate {
        doc: doc.into(),
        range,
        text: String::new(),
    }
}

#[test]
fn fuse_takes_the_hits_in_turns_by_rank() {
    let found = vec![
        vec![hit("a", (0, 1)), hit("a", (1, 2)), hit("a", (2, 3))],
        vec![],
        vec![hit("b", (0, 1))],
    ];
    let order: Vec<(&str, At)> = fuse(&found)
        .into_iter()
        .map(|h| (h.doc.as_str(), h.range))
        .collect();
    assert_eq!(
        order,
        [("a", (0, 1)), ("b", (0, 1)), ("a", (1, 2)), ("a", (2, 3))],
        "every search's best, then every search's second"
    );
    assert!(fuse(&[]).is_empty());
}

/// A text of `n` one-sentence paragraphs, and paragraph `k`'s range.
fn paragraphs(n: usize) -> (Text, impl Fn(usize) -> At) {
    let para = |k: usize| format!("Paragraph {k:03} is here.");
    let raw = (0..n).map(para).collect::<Vec<_>>().join("\n\n");
    let at = move |k: usize| {
        let a = k * (para(0).len() + 2);
        (a, a + para(0).len())
    };
    (Text::new(&raw), at)
}

#[test]
fn windows_read_overlapping_windows_once_skip_unknown_texts_and_cap() {
    let (text, at) = paragraphs(PER_STEP + 3);
    let lookup = |doc: &str| (doc == "t").then_some(&text);
    let mut hits = vec![hit("ghost", (0, 4)), hit("t", at(0))];
    // The same paragraph again, by a hit inside it.
    let (a, _) = at(0);
    hits.push(hit("t", (a + 2, a + 5)));
    hits.extend((1..PER_STEP + 3).map(|k| hit("t", at(k))));
    let refs: Vec<&Candidate> = hits.iter().collect();

    let (listed, beyond) = windows(refs.clone(), lookup, false, &Knobs::default());
    assert_eq!(listed.len(), PER_STEP, "capped");
    assert!(
        beyond.is_empty(),
        "beyond the cap is read only for the trace"
    );
    assert_eq!(listed[0].window, at(0), "a hit widened to its paragraph");
    assert_eq!(listed[1].window, at(1), "the overlapping hit read once");
    assert!(listed.iter().all(|p| p.doc == "t"), "no text, no passage");
    assert_eq!(listed[0].text, text.slice(at(0)));

    let (traced, beyond) = windows(refs, lookup, true, &Knobs::default());
    assert_eq!(traced, listed, "the trace changes nothing read");
    assert_eq!(
        beyond.iter().map(|p| p.window).collect::<Vec<_>>(),
        [at(PER_STEP), at(PER_STEP + 1), at(PER_STEP + 2)]
    );
}

#[test]
fn a_step_is_searched_by_its_own_long_sentences_not_already_queried() {
    let step = "The ledger shows every sailing of the ferry.  Too short. The tide   tables were wrong at the turn.";
    assert_eq!(
        with_own_sentences(
            vec![
                "q".into(),
                "The ledger shows every sailing of the  ferry.".into()
            ],
            step,
            SENTENCE_WORDS
        ),
        [
            "q",
            "The ledger shows every sailing of the  ferry.",
            "The tide tables were wrong at the turn."
        ]
    );
}

fn step(text: &str, at: usize) -> Step {
    Step {
        range: (at, at + text.chars().count()),
        heading: "H".into(),
        text: text.into(),
        at,
    }
}

#[test]
fn the_frame_is_the_sections_two_steps_before_and_one_after() {
    let mut steps: Vec<Step> = ["a", "b", "c", "d", "e"].map(|t| step(t, 0)).into();
    steps[1].heading = "Other".into();
    let f = StepFrame::of(&steps, 3);
    assert_eq!(
        (f.before.as_str(), f.after.as_str()),
        ("c", "e"),
        "b is another section's"
    );
    let f = StepFrame::of(&steps, 0);
    assert_eq!((f.before.as_str(), f.after.as_str()), ("", ""));
}

#[test]
fn a_screen_reply_names_the_passages_it_was_shown_by_their_place_in_the_step() {
    let reply = json!({"passages": [
        {"p": 2, "speaks": true, "says": "s", "quote": "q"},
        {"p": 1, "speaks": false},
        {"p": 4, "speaks": true},
        {"p": 0, "speaks": true},
        {"speaks": true},
        {"p": 2, "speaks": "yes"}
    ]});
    let got = named(&reply, 8, 3);
    let ps: Vec<(usize, bool)> = got.iter().map(|(p, x)| (*p, x.speaks)).collect();
    assert_eq!(
        ps,
        [(10, true), (9, false), (10, false)],
        "in the listing only, each as often as named, a speaks that is no bool read as no"
    );
    assert_eq!(
        (got[0].1.says.as_str(), got[0].1.quote.as_str()),
        ("s", "q")
    );
    assert!(named(&json!({"other": []}), 0, 8).is_empty());
}

#[test]
fn a_first_readings_verdict_reads_its_relation_then_its_stance() {
    let v = |x: Value| verdict(&x);
    for silent in [
        json!({"speaks": false, "relation": "supports", "stance": "author"}),
        json!({"relation": "supports", "stance": "author"}),
        json!({"speaks": true, "relation": "refutes", "stance": "author"}),
    ] {
        assert_eq!(v(silent.clone()), Verdict::Silent, "{silent}");
    }
    assert_eq!(
        v(json!({"speaks": true, "relation": "nuances", "stance": "narrator"})),
        Verdict::UnknownStance,
        "the stance is read before the evidence is looked for"
    );
    for r in ["contradicts", "answers_otherwise", "nuances", "tests_edge"] {
        assert_eq!(
            v(json!({"speaks": true, "relation": r, "stance": "author"})),
            Verdict::PushesBack,
            "{r}"
        );
    }
    for r in ["supports", "is_source"] {
        assert_eq!(
            v(json!({"speaks": true, "relation": r, "stance": "reported"})),
            Verdict::Backs,
            "{r}"
        );
    }
}

#[test]
fn a_pushback_stands_only_with_both_its_words_found_verbatim() {
    let book = Text::new("Before. The rent \u{201c}rises\u{201d} always. After.");
    let s = step("Rent never rises, I say.", 100);
    let window = (0, book.len());
    let reading = |relation: &str, limit: &str, limited: &str| json!({"relation": relation, "limit": limit, "limited": limited});
    let e = Evidence::Legacy;
    let both = reading("nuances", "rent \"rises\" always", "never rises");
    let pointed = e.point(&both, Some(&book), window, &s);
    assert_eq!(
        book.slice(pointed.limit.unwrap()),
        "rent \u{201c}rises\u{201d} always"
    );
    assert_eq!(
        pointed.limited,
        Some((105, 116)),
        "in the writer's document"
    );
    assert!(pointed.found() && e.stands(&both, Some(&book), window, &s));
    for (r, why) in [
        (
            reading("nuances", "rent rises", "never falls"),
            "the step's words not in it",
        ),
        (
            reading("contradicts", "rent falls", "never rises"),
            "the passage's words not in it",
        ),
        (reading("answers_otherwise", "", ""), "no evidence given"),
    ] {
        assert!(!e.stands(&r, Some(&book), window, &s), "{why}");
    }
    assert!(!e.stands(&both, None, window, &s), "no text, no evidence");
    assert!(
        !e.stands(&both, Some(&book), (0, 8), &s),
        "only inside the window"
    );
    for r in ["supports", "is_source", "refutes", ""] {
        assert!(
            e.stands(&reading(r, "", ""), None, window, &s),
            "{r} needs none"
        );
    }
}

fn related(p: usize, relation: &str, strength: Value) -> RelatedPassage {
    RelatedPassage {
        p,
        doc: "d".into(),
        window: (0, 1),
        range: (0, 1),
        shown: String::new(),
        reading: json!({"relation": relation, "strength": strength}),
    }
}

#[test]
fn the_keep_keeps_the_strongest_of_each_group_ties_in_the_order_related() {
    let got = Keep::Legacy.run(
        vec![
            related(1, "supports", json!(1)),
            related(2, "nuances", json!(2)),
            related(3, "is_source", json!(3)),
            related(4, "contradicts", json!(null)),
            related(5, "answers_otherwise", json!(300)),
            related(6, "nuances", json!(2)),
            related(7, "supports", json!(1)),
        ],
        2,
        1,
    );
    let ps = |v: &[RelatedPassage]| v.iter().map(|r| r.p).collect::<Vec<_>>();
    assert_eq!(
        ps(&got.kept),
        [5, 2, 3],
        "facing first, a strength past u8 the strongest"
    );
    assert_eq!(
        ps(&got.cut),
        [6, 4, 1, 7],
        "a tie in the order related, none read as 0"
    );
    let ranks: Vec<(usize, &str, u32, bool)> = got
        .ranks
        .iter()
        .map(|(p, k)| (*p, k.group.as_str(), k.rank, k.kept))
        .collect();
    assert_eq!(
        ranks,
        [
            (5, "facing", 0, true),
            (2, "facing", 1, true),
            (6, "facing", 2, false),
            (4, "facing", 3, false),
            (3, "cited", 0, true),
            (1, "cited", 1, false),
            (7, "cited", 2, false),
        ]
    );
    let none = Keep::Legacy.run(vec![related(1, "supports", json!(3))], 0, 0);
    assert!(none.kept.is_empty() && none.cut.len() == 1);
}

#[test]
fn two_readings_agree_only_when_the_second_stands_on_its_evidence() {
    let first = json!({"speaks": true, "relation": "nuances", "stance": "reported"});
    let second = json!({"speaks": true, "relation": "nuances", "stance": "reported"});
    let nuances = Reading {
        relation: Relation::Nuances,
        stance: oicp_types::consult::Stance::Reported,
    };
    assert_eq!(
        Agree::Legacy.run(&first, &second, true),
        Agreement {
            outcome: Outcome::Agreed(nuances),
            taken: Some(nuances)
        }
    );
    assert_eq!(
        Agree::Legacy.run(&first, &second, false),
        Agreement {
            outcome: Outcome::Withheld,
            taken: None
        },
        "a second reading pointing to nothing is no reading to agree with"
    );
    let silent = json!({"speaks": false, "relation": "nuances", "stance": "reported"});
    assert_eq!(
        Agree::Legacy.run(&first, &silent, true),
        Agreement {
            outcome: Outcome::Withheld,
            taken: None
        }
    );
    let unknown = json!({"speaks": true, "relation": "nuances", "stance": "narrator"});
    let got = Agree::Legacy.run(&unknown, &second, true);
    assert_eq!(got.outcome, Outcome::Withheld);
    assert_eq!(
        got.taken,
        Some(nuances),
        "the second's own terms, whatever the first's"
    );
}

#[test]
fn a_passage_is_marked_as_far_as_it_got_and_why_the_latest_stage_stopped_it() {
    use Mark as M;
    let path = |marks: &[Mark]| marks.iter().fold(LISTED, |at, &m| mark(at, m));
    let cases: [(&[Mark], Marked); 14] = [
        (&[], LISTED),
        (&[M::ScreenFailed], (Stage::Read, Some(Why::ScreenFailed))),
        (&[M::Spoke], (Stage::Spoke, Some(Why::NoRelation))),
        (
            &[M::Spoke, M::RelateFailed],
            (Stage::Spoke, Some(Why::RelateFailed)),
        ),
        (
            &[M::Spoke, M::Unquoted],
            (Stage::Unquoted, Some(Why::Unquoted)),
        ),
        (
            &[M::Spoke, M::Unevidenced],
            (Stage::Unevidenced, Some(Why::Unevidenced)),
        ),
        (
            &[M::Spoke, M::UnknownStance],
            (Stage::UnknownStance, Some(Why::UnknownStance)),
        ),
        (
            &[M::Spoke, M::Related],
            (Stage::Related, Some(Why::NoRelation)),
        ),
        (
            &[M::Spoke, M::Related, M::Cut],
            (Stage::Cut, Some(Why::Cut)),
        ),
        (
            &[M::Spoke, M::Related, M::SecondFailed],
            (Stage::Related, Some(Why::SecondFailed)),
        ),
        (
            &[M::Spoke, M::Related, M::Withheld],
            (Stage::Withheld, Some(Why::SecondDisagreed)),
        ),
        (&[M::Spoke, M::Related, M::Shown], (Stage::Shown, None)),
        // A passage the screen named twice: cut once, shown once.
        (
            &[M::Spoke, M::Spoke, M::Related, M::Related, M::Cut, M::Shown],
            (Stage::Shown, None),
        ),
        // Cut after shown: the stage stays the furthest, the why the latest.
        (
            &[M::Spoke, M::Related, M::Shown, M::Cut],
            (Stage::Shown, Some(Why::Cut)),
        ),
    ];
    for (marks, want) in cases {
        assert_eq!(path(marks), want, "{marks:?}");
    }
    assert_eq!(BEYOND, (Stage::OverCap, Some(Why::OverCap)));
}

#[test]
fn every_stage_has_its_own_rev_and_the_graph_names_them_in_order() {
    let revs = Profile::Legacy.revs();
    let stages: Vec<&str> = revs.iter().map(|s| s.stage).collect();
    assert_eq!(
        stages,
        [
            "map", "queries", "retrieve", "screen", "relate", "evidence", "keep", "second",
            "agree", "words"
        ]
    );
    assert!(revs.iter().all(|s| s.adapter == "legacy"));
    for s in &revs {
        assert!(
            s.rev.len() == 12 && s.rev.chars().all(|c| c.is_ascii_hexdigit()),
            "{s:?}"
        );
    }
    let mut distinct: Vec<&str> = revs.iter().map(|s| s.rev.as_str()).collect();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), revs.len(), "no two stages share a rev");
    assert_eq!(Profile::Legacy.rev(), graph_rev(&revs));

    // Any one stage's rev moved moves the graph's; their order counts too.
    for k in 0..revs.len() {
        let mut moved = revs.clone();
        moved[k].rev = "000000000000".into();
        assert_ne!(
            graph_rev(&moved),
            Profile::Legacy.rev(),
            "{}",
            revs[k].stage
        );
    }
    let mut swapped = revs.clone();
    swapped.swap(3, 4);
    assert_ne!(graph_rev(&swapped), Profile::Legacy.rev(), "graph order");
}

#[test]
fn a_stage_rev_changes_with_its_prompts_bytes_and_each_constant_it_reads() {
    let reads = Relate::Legacy.reads(&Knobs::default());
    let base = stage_rev("relate", "legacy", reads.prompt, &reads.constants);
    assert_eq!(base, Relate::Legacy.rev(&Knobs::default()));
    let mut prompt = reads.prompt.to_string();
    prompt.push(' ');
    assert_ne!(
        stage_rev("relate", "legacy", &prompt, &reads.constants),
        base
    );
    for k in 0..reads.constants.len() {
        let mut changed = reads.constants.to_vec();
        changed[k].1 += 1;
        assert_ne!(
            stage_rev("relate", "legacy", reads.prompt, &changed),
            base,
            "{}",
            changed[k].0
        );
    }
    assert_ne!(
        stage_rev("relate", "other", reads.prompt, &reads.constants),
        base,
        "the adapter"
    );
    assert_ne!(
        Evidence::Legacy.rev(&Knobs::default()),
        Agree::Legacy.rev(&Knobs::default()),
        "two adapters without prompts, each its own rev"
    );
}

/// The legacy consulter rev is the one consult named before it was a graph,
/// and covers everything the graph's covers: every stage prompt is one of
/// `data/consult_prompts.json`'s, and every constant a stage reads is in
/// `READING` at its value. So no change the graph's rev sees leaves the
/// consulter's unchanged.
#[test]
fn the_legacy_consulter_rev_is_the_one_named_before_and_covers_the_graphs() {
    use super::super::{extract, PROMPTS_JSON};
    assert_eq!(
        Profile::Legacy.consulter_rev(),
        revision(&extract::consulter_prompts(), &extract::consulter_reading())
    );
    let ports = Ports::LEGACY;
    let k = Knobs::default();
    let reads = [
        ports.retrieve.reads(&k),
        ports.screen.reads(&k),
        ports.relate.reads(&k),
        ports.evidence.reads(&k),
        ports.keep.reads(&k),
        ports.second.reads(&k),
        ports.agree.reads(&k),
        ports.words.reads(&k),
        Reads {
            prompt: &PROMPTS.map,
            constants: map_reads(&k),
        },
        Reads {
            prompt: &PROMPTS.queries,
            constants: queries_reads(&k),
        },
    ];
    let prompts: serde_json::Map<String, Value> = serde_json::from_str(PROMPTS_JSON).unwrap();
    for r in &reads {
        assert!(
            r.prompt.is_empty() || prompts.values().any(|p| p.as_str() == Some(r.prompt)),
            "a stage's prompt is the librarian's"
        );
        for c in &r.constants {
            assert!(READING.contains(c), "{c:?} is in READING at its value");
        }
    }
    let read: Vec<&str> = reads
        .iter()
        .flat_map(|r| r.constants.iter().map(|(n, _)| *n))
        .collect();
    for (name, _) in READING {
        assert!(read.contains(name), "{name} is read by a stage");
    }
    assert_eq!(
        prompts.len(),
        reads.iter().filter(|r| !r.prompt.is_empty()).count(),
        "every prompt is a stage's"
    );
}

/// S2's batches keyed by content (`spec/CONSULT.md` S2): the facts
/// profile's screen lists a passage beside the same passages, in the same
/// place, however retrieval ordered them; the legacy one keeps the listing.
#[test]
fn the_content_keyed_screen_batches_by_content_never_by_position() {
    let passage = |n: usize| Passage {
        doc: "d".into(),
        window: (n * 10, n * 10 + 9),
        text: format!("Passage {n} of the book."),
    };
    let listed: Vec<Passage> = (0..11).map(passage).collect();
    let mut shuffled = listed.clone();
    shuffled.reverse();
    shuffled.swap(2, 7);
    let texts = |ps: &[Passage]| -> Vec<Vec<String>> {
        batches(&by_content(ps), 4)
            .into_iter()
            .map(|b| b.into_iter().map(|k| ps[k].text.clone()).collect())
            .collect()
    };
    assert_eq!(
        texts(&listed),
        texts(&shuffled),
        "the same batches, in order"
    );
    assert_eq!(texts(&listed).len(), 3);
    let mut seen: Vec<usize> = by_content(&listed);
    seen.sort_unstable();
    assert_eq!(seen, (0..11).collect::<Vec<_>>(), "every passage once");
    let position: Vec<usize> = (0..11).collect();
    assert_eq!(
        batches(&position, 4),
        [vec![0, 1, 2, 3], vec![4, 5, 6, 7], vec![8, 9, 10]],
        "the legacy batches: the listing, cut"
    );
    assert_ne!(
        Screen::ByContent.rev(&Knobs::default()),
        Screen::Legacy.rev(&Knobs::default())
    );
}

/// A library with nothing in it: the screen reads none.
struct Empty;

#[async_trait::async_trait]
impl Library for Empty {
    async fn search(&self, _: &str, _: usize) -> Result<Vec<Candidate>, String> {
        Ok(Vec::new())
    }
    fn text(&self, _: &str) -> Option<&Text> {
        None
    }
}

/// The prompts `screen` asks of `passages`, as sent, sorted, and what it
/// answered, each passage by its text.
async fn screened(screen: Screen, passages: &[Passage]) -> (Vec<String>, Vec<String>) {
    use crate::consult::extract::tests::{always, asker, fake, models, zai};
    let reply = r#"{"passages": [{"p": 1, "speaks": true, "says": "", "quote": ""}]}"#;
    let (addr, seen) = fake(always(reply)).await;
    let dir = tempfile::tempdir().unwrap();
    let zai = zai(addr, &dir.path().join("reader.jsonl"));
    let models = models(&zai);
    let asker = asker(&models);
    let knobs = Knobs {
        screen: 4,
        ..Knobs::default()
    };
    let steps = [step("The tide tables were wrong at the turn.", 0)];
    let titles = HashMap::new();
    let cx = Cx {
        asker: &asker,
        knobs: &knobs,
        hold: None,
        library: &Empty,
        titles: &titles,
        steps: &steps,
    };
    let frame = StepFrame::of(&steps, 0);
    let answered: Vec<String> = screen
        .run(&cx, &frame, passages)
        .await
        .into_iter()
        .flat_map(|s| match s {
            Screened::Answered(named) => named
                .into_iter()
                .map(|(p, _)| passages[p - 1].text.clone())
                .collect::<Vec<_>>(),
            Screened::Failed { .. } => panic!("the fake answers"),
        })
        .collect();
    let mut prompts = seen.lock().unwrap().clone();
    prompts.sort();
    (prompts, answered)
}

/// The content-keyed screen asks the same prompts, and its answers name
/// the same passages, however the listing is ordered; the legacy screen's
/// prompts follow the listing.
#[tokio::test]
async fn the_content_keyed_screen_asks_the_same_batches_whatever_the_listing() {
    let passage = |n: usize| Passage {
        doc: "d".into(),
        window: (n * 10, n * 10 + 9),
        text: format!("Passage {n} of the book."),
    };
    let listed: Vec<Passage> = (0..9).map(passage).collect();
    let mut shuffled = listed.clone();
    shuffled.reverse();
    shuffled.swap(1, 6);
    let (a, said_a) = screened(Screen::ByContent, &listed).await;
    let (b, said_b) = screened(Screen::ByContent, &shuffled).await;
    assert_eq!(a.len(), 3, "nine passages, four to a call");
    assert_eq!(a, b, "the same batches");
    let (mut said_a, mut said_b) = (said_a, said_b);
    said_a.sort();
    said_b.sort();
    assert_eq!(said_a, said_b, "the same passages named, by their place");
    let (c, _) = screened(Screen::Legacy, &listed).await;
    let (d, _) = screened(Screen::Legacy, &shuffled).await;
    assert_ne!(c, d, "the legacy screen batches by position");
}
