//! Candidate document selection: counts are scope, not proof of absence.
use ceek_records::select;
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
fn exact_metadata_conjunction_and_case_sensitive_unicode_literal() {
    let docs = vec![
        doc(
            "d-b",
            &[("author", "Ada"), ("kind", "letter"), ("place", "Zürich")],
            "Å🚋 cost £32",
        ),
        doc(
            "d-a",
            &[("author", "Ada"), ("kind", "memo"), ("place", "Zürich")],
            "Å🚋 note",
        ),
        doc(
            "d-c",
            &[("author", "Grace"), ("kind", "letter"), ("place", "Zürich")],
            "Å🚋 cost £32",
        ),
    ];

    // Both metadata keys must hold on the same document.
    let selected = select(
        &docs,
        &fields(&[("author", "Ada"), ("kind", "letter")]),
        None,
        10,
    )
    .unwrap();
    assert_eq!(selected.total, 1);
    assert_eq!(selected.ids, ["d-b"]);

    // Unicode is matched as a case-sensitive literal, not folded.
    let selected = select(&docs, &fields(&[("place", "Zürich")]), Some("£32"), 10).unwrap();
    assert_eq!(selected.total, 2);
    assert_eq!(selected.ids, ["d-b", "d-c"]);
    let selected = select(&docs, &BTreeMap::new(), Some("å🚋"), 10).unwrap();
    assert_eq!(selected.total, 0);
    assert!(selected.ids.is_empty());
    let selected = select(&docs, &BTreeMap::new(), Some("Å🚋"), 10).unwrap();
    assert_eq!(selected.total, 3);
}

#[test]
fn reordered_input_gives_the_same_order_and_counts() {
    let docs = vec![
        doc("b", &[("author", "Ada")], "shared 🚋"),
        doc("c", &[("author", "Grace")], "shared 🚋"),
        doc("a", &[("author", "Ada")], "shared 🚋"),
    ];
    let mut reversed = docs.clone();
    reversed.reverse();
    let filter = fields(&[("author", "Ada")]);
    let forward = select(&docs, &filter, Some("🚋"), 10).unwrap();
    let backward = select(&reversed, &filter, Some("🚋"), 10).unwrap();
    assert_eq!(forward.total, 2);
    assert_eq!(forward.ids, ["a", "b"]);
    assert_eq!(forward, backward);
}

#[test]
fn a_known_key_with_no_matches_is_a_true_zero() {
    let docs = vec![
        doc("a", &[("author", "Ada")], "alpha"),
        doc("b", &[("author", "Grace")], "beta"),
    ];
    let selected = select(&docs, &fields(&[("author", "Nobody")]), None, 5).unwrap();
    assert_eq!(selected.total, 0);
    assert!(selected.ids.is_empty());
    let selected = select(&docs, &fields(&[("author", "Ada")]), Some("missing"), 5).unwrap();
    assert_eq!(selected.total, 0);
    assert!(selected.ids.is_empty());
}

#[test]
fn ten_ids_returned_from_ninety_three_matches_with_total_counted_first() {
    let docs: Vec<_> = (0..93)
        .rev()
        .map(|i| {
            doc(
                &format!("doc-{i:02}"),
                &[("author", "Ada")],
                "the same candidate text",
            )
        })
        .chain(std::iter::once(doc(
            "other",
            &[("author", "Grace")],
            "the same candidate text",
        )))
        .collect();
    let selected = select(&docs, &fields(&[("author", "Ada")]), Some("candidate"), 10).unwrap();
    assert_eq!(selected.total, 93);
    let expected: Vec<String> = (0..10).map(|i| format!("doc-{i:02}")).collect();
    assert_eq!(selected.ids, expected);
}

#[test]
fn refuses_duplicate_ids_unknown_keys_empty_literals_and_zero_limits() {
    let docs = vec![
        doc("a", &[("author", "Ada")], "alpha"),
        doc("a", &[("author", "Ada")], "alpha"),
    ];
    assert!(matches!(
        select(&docs, &BTreeMap::new(), None, 1),
        Err(Refusal::Invalid(_))
    ));

    let docs = vec![doc("a", &[("author", "Ada")], "alpha")];
    assert!(matches!(
        select(&docs, &fields(&[("nope", "x")]), None, 1),
        Err(Refusal::Unknown(key)) if key == "nope"
    ));
    assert!(matches!(
        select(&docs, &BTreeMap::new(), Some(""), 1),
        Err(Refusal::Invalid(_))
    ));
    assert!(matches!(
        select(&docs, &BTreeMap::new(), None, 0),
        Err(Refusal::Invalid(_))
    ));
}
