//! Exact metadata equijoin over two pinned document slices: deterministic
//! many-to-many edges, totals before paging, and absent versus blank keys.
use ceek_records::{Link, links};
use corpus_protocol::{CorpusRef, Custody, Document, Refusal};
use std::collections::BTreeSet;

fn doc(id: &str, metadata: &[(&str, &str)], text: &str) -> Document {
    Document {
        id: id.into(),
        origin: format!("{id}.md"),
        custody: Custody::Public,
        metadata: metadata
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
        text: text.into(),
    }
}

fn pin(corpus: &str, revision: &str) -> CorpusRef {
    CorpusRef {
        version: 1,
        corpus: corpus.into(),
        revision: revision.into(),
    }
}

fn edge(left: &str, right: &str) -> Link {
    Link {
        left: left.into(),
        right: right.into(),
    }
}

#[test]
fn joins_two_sources_with_repeated_keys_many_to_many() {
    let left_pin = pin("speeches", "rev-left");
    let right_pin = pin("trades", "rev-right");
    let left = vec![
        doc("s1", &[("member", "khanna"), ("day", "10")], "speech one"),
        doc("s2", &[("member", "khanna"), ("day", "11")], "speech two"),
        doc("s3", &[("member", "carter"), ("day", "10")], "speech three"),
    ];
    let right = vec![
        doc("t1", &[("member", "khanna"), ("day", "10")], "trade one"),
        doc("t2", &[("member", "khanna"), ("day", "11")], "trade two"),
        doc("t3", &[("member", "khanna"), ("day", "10")], "trade three"),
        doc("t4", &[("member", "carter"), ("day", "10")], "trade four"),
    ];

    let result = links(
        &left_pin, &left, &right_pin, &right, "member", "member", 0, 10,
    )
    .unwrap();
    assert_eq!(result.left, left_pin);
    assert_eq!(result.right, right_pin);
    assert_eq!(result.left_missing, 0);
    assert_eq!(result.right_missing, 0);
    assert_eq!(result.left_unmatched, 0);
    assert_eq!(result.right_unmatched, 0);
    assert_eq!(result.total, 7);
    assert_eq!(
        result.edges,
        vec![
            edge("s1", "t1"),
            edge("s1", "t2"),
            edge("s1", "t3"),
            edge("s2", "t1"),
            edge("s2", "t2"),
            edge("s2", "t3"),
            edge("s3", "t4"),
        ]
    );
}

#[test]
fn joins_on_different_fields_on_each_side() {
    let left = vec![
        doc("a", &[("speaker", "Ada"), ("topic", "bills")], "speech"),
        doc("b", &[("speaker", "Grace")], "speech"),
    ];
    let right = vec![
        doc("x", &[("owner", "Ada"), ("kind", "bill")], "trade"),
        doc("y", &[("owner", "Ada"), ("kind", "gift")], "gift"),
        doc("z", &[("owner", "Ada"), ("kind", "bill")], "bill two"),
        doc("w", &[("owner", "Grace"), ("kind", "bill")], "bill three"),
    ];
    let result = links(
        &pin("left", "1"),
        &left,
        &pin("right", "2"),
        &right,
        "speaker",
        "owner",
        0,
        10,
    )
    .unwrap();
    assert_eq!(
        result.edges,
        vec![
            edge("a", "x"),
            edge("a", "y"),
            edge("a", "z"),
            edge("b", "w"),
        ]
    );
    assert_eq!(result.total, 4);
    assert_eq!(result.left_unmatched, 0);
    assert_eq!(result.right_unmatched, 0);
}

#[test]
fn reordered_input_gives_the_same_edges_and_counts() {
    let left = vec![
        doc("b", &[("key", "same")], "left b"),
        doc("a", &[("key", "same")], "left a"),
        doc("c", &[("key", "other")], "left c"),
    ];
    let right = vec![
        doc("y", &[("key", "same")], "right y"),
        doc("x", &[("key", "same")], "right x"),
    ];
    let mut left_rev = left.clone();
    left_rev.reverse();
    let mut right_rev = right.clone();
    right_rev.reverse();

    let forward = links(
        &pin("l", "1"),
        &left,
        &pin("r", "1"),
        &right,
        "key",
        "key",
        0,
        10,
    )
    .unwrap();
    let backward = links(
        &pin("l", "1"),
        &left_rev,
        &pin("r", "1"),
        &right_rev,
        "key",
        "key",
        0,
        10,
    )
    .unwrap();
    assert_eq!(forward, backward);
    assert_eq!(
        forward.edges,
        vec![
            edge("a", "x"),
            edge("a", "y"),
            edge("b", "x"),
            edge("b", "y"),
        ]
    );
    assert_eq!(forward.left_unmatched, 1);
    assert_eq!(forward.right_unmatched, 0);
}

#[test]
fn absent_and_blank_keys_are_distinct_and_missing_values_are_counted() {
    let left = vec![
        doc("a", &[("key", "")], "blank key"),
        doc("b", &[("key", "shared")], "present key"),
        doc("c", &[("other", "x")], "absent key"),
        doc("d", &[("key", "lonely")], "unmatched key"),
    ];
    let right = vec![
        doc("x", &[("key", "")], "blank key"),
        doc("y", &[("key", "shared")], "present key"),
        doc("z", &[("other", "x")], "absent key"),
        doc("w", &[("key", "orphan")], "unmatched key"),
    ];
    let result = links(
        &pin("l", "1"),
        &left,
        &pin("r", "1"),
        &right,
        "key",
        "key",
        0,
        10,
    )
    .unwrap();
    assert_eq!(result.left_missing, 1);
    assert_eq!(result.right_missing, 1);
    assert_eq!(result.left_unmatched, 1);
    assert_eq!(result.right_unmatched, 1);
    assert_eq!(result.total, 2);
    assert_eq!(result.edges, vec![edge("a", "x"), edge("b", "y")]);
}

#[test]
fn paginates_edges_without_changing_totals_or_counts() {
    let left: Vec<_> = (0..5)
        .map(|i| doc(&format!("l{i}"), &[("k", "v")], "left"))
        .collect();
    let right: Vec<_> = (0..4)
        .map(|i| doc(&format!("r{i}"), &[("k", "v")], "right"))
        .collect();
    let left_pin = pin("l", "1");
    let right_pin = pin("r", "1");

    let first = links(&left_pin, &left, &right_pin, &right, "k", "k", 0, 3).unwrap();
    assert_eq!(first.total, 20);
    assert_eq!(first.left_missing, 0);
    assert_eq!(first.right_missing, 0);
    assert_eq!(first.left_unmatched, 0);
    assert_eq!(first.right_unmatched, 0);
    assert_eq!(first.edges.len(), 3);
    assert_eq!(
        first.edges,
        vec![edge("l0", "r0"), edge("l0", "r1"), edge("l0", "r2")]
    );

    let middle = links(&left_pin, &left, &right_pin, &right, "k", "k", 3, 3).unwrap();
    assert_eq!(middle.total, 20);
    assert_eq!(
        middle.edges,
        vec![edge("l0", "r3"), edge("l1", "r0"), edge("l1", "r1")]
    );

    let mut seen = BTreeSet::new();
    let mut count = 0;
    for page in 0..7 {
        let chunk = links(&left_pin, &left, &right_pin, &right, "k", "k", page * 3, 3).unwrap();
        assert_eq!(chunk.total, 20);
        assert_eq!(chunk.left_missing, 0);
        assert_eq!(chunk.right_missing, 0);
        for item in chunk.edges {
            assert!(seen.insert((item.left.clone(), item.right.clone())));
            count += 1;
        }
    }
    assert_eq!(count, 20);
    assert_eq!(seen.len(), 20);

    let past = links(&left_pin, &left, &right_pin, &right, "k", "k", 50, 3).unwrap();
    assert_eq!(past.total, 20);
    assert!(past.edges.is_empty());

    let overflow = links(
        &left_pin,
        &left,
        &right_pin,
        &right,
        "k",
        "k",
        usize::MAX,
        3,
    )
    .unwrap();
    assert_eq!(overflow.total, 20);
    assert!(overflow.edges.is_empty());
}

#[test]
fn reports_both_pins_and_changes_when_a_pin_changes() {
    let left = vec![doc("a", &[("k", "v")], "left")];
    let right = vec![doc("x", &[("k", "v")], "right")];
    let first = links(
        &pin("left-corpus", "rev-a"),
        &left,
        &pin("right-corpus", "rev-x"),
        &right,
        "k",
        "k",
        0,
        10,
    )
    .unwrap();
    assert_eq!(first.left, pin("left-corpus", "rev-a"));
    assert_eq!(first.right, pin("right-corpus", "rev-x"));

    let changed = links(
        &pin("left-corpus", "rev-b"),
        &left,
        &pin("right-corpus", "rev-x"),
        &right,
        "k",
        "k",
        0,
        10,
    )
    .unwrap();
    assert_eq!(changed.left, pin("left-corpus", "rev-b"));
    assert_eq!(changed.right, pin("right-corpus", "rev-x"));
    assert_ne!(first.left, changed.left);
    assert_eq!(first.edges, changed.edges);

    let changed_right = links(
        &pin("left-corpus", "rev-a"),
        &left,
        &pin("right-corpus", "rev-y"),
        &right,
        "k",
        "k",
        0,
        10,
    )
    .unwrap();
    assert_eq!(changed_right.right, pin("right-corpus", "rev-y"));
    assert_eq!(changed_right.left, first.left);
}

#[test]
fn refuses_invalid_fields_duplicate_ids_and_zero_limit() {
    let left = vec![
        doc("a", &[("k", "v")], "left"),
        doc("a", &[("k", "v")], "left duplicate"),
    ];
    let right = vec![doc("x", &[("k", "v")], "right")];
    let lp = pin("l", "1");
    let rp = pin("r", "1");
    assert!(matches!(
        links(&lp, &left, &rp, &right, "k", "k", 0, 1),
        Err(Refusal::Invalid(_))
    ));

    let left = vec![doc("a", &[("k", "v")], "left")];
    let right = vec![
        doc("x", &[("k", "v")], "right"),
        doc("x", &[("k", "v")], "right duplicate"),
    ];
    assert!(matches!(
        links(&lp, &left, &rp, &right, "k", "k", 0, 1),
        Err(Refusal::Invalid(_))
    ));

    let right = vec![doc("x", &[("k", "v")], "right")];
    assert!(matches!(
        links(&lp, &left, &rp, &right, "nope", "k", 0, 1),
        Err(Refusal::Unknown(key)) if key == "nope"
    ));
    assert!(matches!(
        links(&lp, &left, &rp, &right, "k", "nope", 0, 1),
        Err(Refusal::Unknown(key)) if key == "nope"
    ));
    assert!(matches!(
        links(&lp, &left, &rp, &right, "k", "k", 0, 0),
        Err(Refusal::Invalid(_))
    ));

    let no_key = vec![doc("a", &[("other", "v")], "left")];
    let right = vec![doc("x", &[("k", "v")], "right")];
    assert!(matches!(
        links(&lp, &no_key, &rp, &right, "k", "k", 0, 1),
        Err(Refusal::Unknown(key)) if key == "k"
    ));
}
