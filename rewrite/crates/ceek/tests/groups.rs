//! Metadata groups over every match: paging groups never hides the totals.
use ceek_records::groups;
use corpus_protocol::{Custody, Document, Refusal};
use std::collections::BTreeMap;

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

fn fields(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

#[test]
fn pages_groups_by_key_and_counts_all_matches_before_paging() {
    let docs = vec![
        doc("a", &[("author", "Ada"), ("category", "civic")], "alpha"),
        doc("b", &[("author", "Ada"), ("category", "civic")], "alpha"),
        doc("c", &[("author", "Ada"), ("category", "civic")], "alpha"),
        doc("d", &[("author", "Ada"), ("category", "labour")], "alpha"),
        doc("e", &[("author", "Ada"), ("category", "labour")], "alpha"),
        doc("f", &[("author", "Ada"), ("category", "sport")], "alpha"),
        doc("g", &[("author", "Ada"), ("category", "")], "alpha"),
        doc("h", &[("author", "Ada")], "alpha"),
        doc("z", &[("author", "Grace"), ("category", "other")], "alpha"),
    ];
    let filter = fields(&[("author", "Ada")]);

    let first = groups(&docs, &filter, None, "category", 0, 2).unwrap();
    assert_eq!(first.matched, 8);
    assert_eq!(first.missing, 1);
    assert_eq!(first.total_groups, 4);
    assert_eq!(first.counts, [("".to_owned(), 1), ("civic".to_owned(), 3)]);

    let second = groups(&docs, &filter, None, "category", 2, 2).unwrap();
    assert_eq!(second.matched, 8);
    assert_eq!(second.missing, 1);
    assert_eq!(second.total_groups, 4);
    assert_eq!(
        second.counts,
        [("labour".to_owned(), 2), ("sport".to_owned(), 1)]
    );

    let third = groups(&docs, &filter, None, "category", 4, 2).unwrap();
    assert_eq!(third.matched, 8);
    assert_eq!(third.missing, 1);
    assert_eq!(third.total_groups, 4);
    assert!(third.counts.is_empty());
}

#[test]
fn reordered_input_gives_the_same_groups_and_counts() {
    let docs = vec![
        doc("b", &[("author", "Ada"), ("kind", "letter")], "shared 🚋"),
        doc("c", &[("author", "Ada"), ("kind", "memo")], "shared 🚋"),
        doc("a", &[("author", "Ada"), ("kind", "letter")], "shared 🚋"),
    ];
    let mut reversed = docs.clone();
    reversed.reverse();
    let filter = fields(&[("author", "Ada")]);
    let forward = groups(&docs, &filter, Some("🚋"), "kind", 0, 10).unwrap();
    let backward = groups(&reversed, &filter, Some("🚋"), "kind", 0, 10).unwrap();
    assert_eq!(forward, backward);
    assert_eq!(forward.matched, 3);
    assert_eq!(forward.missing, 0);
    assert_eq!(forward.total_groups, 2);
    assert_eq!(
        forward.counts,
        [("letter".to_owned(), 2), ("memo".to_owned(), 1)]
    );
}

#[test]
fn absent_and_blank_metadata_are_distinct() {
    let docs = vec![
        doc("a", &[("kind", "trade"), ("owner", "")], "x"),
        doc("b", &[("kind", "trade")], "x"),
        doc("c", &[("kind", "trade")], "x"),
        doc("d", &[("kind", "speech"), ("owner", "Ada")], "x"),
    ];
    let result = groups(&docs, &fields(&[("kind", "trade")]), None, "owner", 0, 10).unwrap();
    assert_eq!(result.matched, 3);
    assert_eq!(result.missing, 2);
    assert_eq!(result.total_groups, 1);
    assert_eq!(result.counts, [("".to_owned(), 1)]);
}

#[test]
fn reuses_literal_matching_and_reports_a_true_zero() {
    let docs = vec![
        doc(
            "a",
            &[("author", "Ada"), ("kind", "letter")],
            "Å🚋 cost £32",
        ),
        doc("b", &[("author", "Ada"), ("kind", "memo")], "Å🚋 note"),
        doc(
            "c",
            &[("author", "Grace"), ("kind", "letter")],
            "Å🚋 cost £32",
        ),
    ];
    let literal = groups(
        &docs,
        &fields(&[("author", "Ada")]),
        Some("£32"),
        "kind",
        0,
        10,
    )
    .unwrap();
    assert_eq!(literal.matched, 1);
    assert_eq!(literal.missing, 0);
    assert_eq!(literal.total_groups, 1);
    assert_eq!(literal.counts, [("letter".to_owned(), 1)]);

    let zero = groups(
        &docs,
        &fields(&[("author", "Ada")]),
        Some("missing"),
        "kind",
        0,
        10,
    )
    .unwrap();
    assert_eq!(zero.matched, 0);
    assert_eq!(zero.missing, 0);
    assert_eq!(zero.total_groups, 0);
    assert!(zero.counts.is_empty());
}

#[test]
fn refuses_duplicate_ids_unknown_by_and_zero_limits() {
    let docs = vec![
        doc("a", &[("author", "Ada"), ("kind", "letter")], "alpha"),
        doc("a", &[("author", "Ada"), ("kind", "letter")], "alpha"),
    ];
    assert!(matches!(
        groups(&docs, &BTreeMap::new(), None, "kind", 0, 1),
        Err(Refusal::Invalid(_))
    ));

    let docs = vec![doc("a", &[("author", "Ada"), ("kind", "letter")], "alpha")];
    assert!(matches!(
        groups(&docs, &BTreeMap::new(), None, "nope", 0, 1),
        Err(Refusal::Unknown(key)) if key == "nope"
    ));
    assert!(matches!(
        groups(&docs, &fields(&[("nope", "x")]), None, "kind", 0, 1),
        Err(Refusal::Unknown(key)) if key == "nope"
    ));
    assert!(matches!(
        groups(&docs, &BTreeMap::new(), Some(""), "kind", 0, 1),
        Err(Refusal::Invalid(_))
    ));
    assert!(matches!(
        groups(&docs, &BTreeMap::new(), None, "kind", 0, 0),
        Err(Refusal::Invalid(_))
    ));
}

#[test]
fn offset_past_the_end_and_offset_overflow_do_not_wrap() {
    let docs = vec![
        doc("a", &[("author", "Ada"), ("kind", "letter")], "alpha"),
        doc("b", &[("author", "Ada"), ("kind", "memo")], "alpha"),
    ];
    let past = groups(&docs, &BTreeMap::new(), None, "kind", 5, 2).unwrap();
    assert_eq!(past.matched, 2);
    assert_eq!(past.missing, 0);
    assert_eq!(past.total_groups, 2);
    assert!(past.counts.is_empty());

    let overflow = groups(&docs, &BTreeMap::new(), None, "kind", usize::MAX, 2).unwrap();
    assert_eq!(overflow.matched, 2);
    assert_eq!(overflow.missing, 0);
    assert_eq!(overflow.total_groups, 2);
    assert!(overflow.counts.is_empty());

    let rest = groups(&docs, &BTreeMap::new(), None, "kind", 1, usize::MAX).unwrap();
    assert_eq!(rest.counts, [("memo".to_owned(), 1)]);
}

#[test]
fn ninety_three_matches_with_a_ten_group_page() {
    let docs: Vec<_> = (0..93)
        .rev()
        .map(|i| {
            doc(
                &format!("doc-{i:02}"),
                &[
                    ("author", "Ada"),
                    ("bucket", &format!("bucket-{:02}", i % 12)),
                ],
                "the same candidate text",
            )
        })
        .chain(std::iter::once(doc(
            "other",
            &[("author", "Grace"), ("bucket", "bucket-00")],
            "the same candidate text",
        )))
        .collect();
    let filter = fields(&[("author", "Ada")]);

    let first = groups(&docs, &filter, Some("candidate"), "bucket", 0, 10).unwrap();
    assert_eq!(first.matched, 93);
    assert_eq!(first.missing, 0);
    assert_eq!(first.total_groups, 12);
    assert_eq!(first.counts.len(), 10);
    let expected: Vec<(String, usize)> = (0..10)
        .map(|i| {
            let count = if i < 9 { 8 } else { 7 };
            (format!("bucket-{i:02}"), count)
        })
        .collect();
    assert_eq!(first.counts, expected);

    let second = groups(&docs, &filter, Some("candidate"), "bucket", 10, 10).unwrap();
    assert_eq!(second.matched, 93);
    assert_eq!(second.total_groups, 12);
    assert_eq!(
        second.counts,
        [("bucket-10".to_owned(), 7), ("bucket-11".to_owned(), 7)]
    );

    let total: usize = first
        .counts
        .iter()
        .chain(&second.counts)
        .map(|(_, n)| n)
        .sum();
    assert_eq!(total, 93);
}
