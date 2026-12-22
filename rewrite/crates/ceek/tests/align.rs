//! Pure alignment of two pinned record lists: explicit join keys and typed
//! values classify agreement, conflicts, one-sided records and unevaluated
//! records; provenance, fields and exact anchors stay separate.
use ceek_records::{
    AlignSpec, Alignment, Candidate, Classification, FieldPair, Provenance, Record, TextAnchor,
    Value, align,
};
use corpus_protocol::{CorpusRef, Custody, Refusal};
use std::collections::BTreeMap;

fn pin(corpus: &str, revision: &str) -> CorpusRef {
    CorpusRef {
        version: 1,
        corpus: corpus.into(),
        revision: revision.into(),
    }
}

fn provenance(corpus: &str, revision: &str, id: &str) -> Provenance {
    Provenance {
        at: pin(corpus, revision),
        document: id.into(),
        origin: format!("{id}.md"),
        custody: Custody::Public,
    }
}

fn fields(pairs: &[(&str, Value)]) -> BTreeMap<String, Value> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect()
}

fn record(
    corpus: &str,
    revision: &str,
    id: &str,
    pairs: &[(&str, Value)],
    text: &str,
    anchor: Option<TextAnchor>,
) -> Record {
    Record {
        provenance: provenance(corpus, revision, id),
        fields: fields(pairs),
        text: text.into(),
        anchor,
    }
}

fn pair(left: &str, right: &str) -> FieldPair {
    FieldPair {
        left: left.into(),
        right: right.into(),
    }
}

fn spec(keys: &[(&str, &str)], values: &[(&str, &str)]) -> AlignSpec {
    AlignSpec {
        keys: keys.iter().map(|(l, r)| pair(l, r)).collect(),
        values: values.iter().map(|(l, r)| pair(l, r)).collect(),
    }
}

fn text(value: &str) -> Value {
    Value::Text(value.into())
}

fn number(value: &str) -> Value {
    Value::number(value).unwrap()
}

fn anchor(start: usize, end: usize, quote: &str) -> Option<TextAnchor> {
    Some(TextAnchor {
        start,
        end,
        quote: quote.into(),
    })
}

fn find(result: &Alignment, classification: Classification) -> Vec<&Candidate> {
    result
        .candidates
        .iter()
        .filter(|candidate| candidate.classification == classification)
        .collect()
}

#[test]
fn classifies_matched_conflicting_left_only_and_right_only_distinctly() {
    let left = vec![
        record(
            "docs",
            "rev-1",
            "docs-default",
            &[("name", text("repeat_penalty")), ("default", number("1.1"))],
            "Default: `1.1`",
            anchor(10, 13, "1.1"),
        ),
        record(
            "docs",
            "rev-1",
            "docs-threads",
            &[("name", text("threads")), ("default", number("4"))],
            "Default: `4`",
            anchor(10, 11, "4"),
        ),
        record(
            "docs",
            "rev-1",
            "docs-extra",
            &[("name", text("extra")), ("default", Value::Bool(true))],
            "",
            None,
        ),
    ];
    let right = vec![
        record(
            "code",
            "rev-9",
            "code-default",
            &[
                ("name", text("repeat_penalty")),
                ("default", number("1.00")),
            ],
            "",
            None,
        ),
        record(
            "code",
            "rev-9",
            "code-threads",
            &[("name", text("threads")), ("default", number("4"))],
            "",
            None,
        ),
        record(
            "code",
            "rev-9",
            "code-extra",
            &[("name", text("other")), ("default", text("x"))],
            "",
            None,
        ),
    ];

    let result = align(
        &left,
        &right,
        &spec(&[("name", "name")], &[("default", "default")]),
    )
    .unwrap();
    assert_eq!(result.count(Classification::Matched), 1);
    assert_eq!(result.count(Classification::Conflicting), 1);
    assert_eq!(result.count(Classification::LeftOnly), 1);
    assert_eq!(result.count(Classification::RightOnly), 1);
    assert_eq!(result.count(Classification::Unevaluated), 0);
    assert_eq!(result.candidates.len(), 4);

    let conflicting = find(&result, Classification::Conflicting);
    assert_eq!(conflicting.len(), 1);
    let candidate = conflicting[0];
    let left_side = candidate.left.as_ref().unwrap();
    let right_side = candidate.right.as_ref().unwrap();
    assert_eq!(
        left_side.provenance,
        provenance("docs", "rev-1", "docs-default")
    );
    assert_eq!(
        right_side.provenance,
        provenance("code", "rev-9", "code-default")
    );
    assert_eq!(
        candidate.differences,
        vec![ceek_records::Difference {
            left_field: "default".into(),
            right_field: "default".into(),
            left: number("1.1"),
            right: number("1.00"),
        }]
    );
    // The left quote stays exact; the field-only right side invents none.
    assert_eq!(left_side.anchor, anchor(10, 13, "1.1"));
    assert_eq!(right_side.anchor, None);
    assert_eq!(left_side.fields.get("name"), Some(&text("repeat_penalty")));
    assert_eq!(right_side.fields.get("default"), Some(&number("1.00")));

    let matched = find(&result, Classification::Matched);
    assert_eq!(
        matched[0].left.as_ref().unwrap().provenance.document,
        "docs-threads"
    );
    assert_eq!(
        matched[0].right.as_ref().unwrap().provenance.document,
        "code-threads"
    );
    assert!(matched[0].differences.is_empty());

    let left_only = find(&result, Classification::LeftOnly);
    assert_eq!(left_only.len(), 1);
    assert_eq!(
        left_only[0].left.as_ref().unwrap().provenance.document,
        "docs-extra"
    );
    assert!(left_only[0].right.is_none());
    assert!(left_only[0].reason.is_none());

    let right_only = find(&result, Classification::RightOnly);
    assert_eq!(right_only.len(), 1);
    assert!(right_only[0].left.is_none());
    assert_eq!(
        right_only[0].right.as_ref().unwrap().provenance.document,
        "code-extra"
    );
}

#[test]
fn duplicate_references_keep_each_provenance_and_report_disagreement() {
    let left = vec![record(
        "minutes",
        "rev-1",
        "minutes-1",
        &[("thread", text("T1")), ("date", text("2026-11-14"))],
        "the meeting set the date",
        None,
    )];
    let right = vec![
        record(
            "mail",
            "rev-2",
            "mail-1",
            &[("thread", text("T1")), ("date", text("2026-11-14"))],
            "the meeting set the date",
            None,
        ),
        record(
            "mail",
            "rev-2",
            "mail-2",
            &[("thread", text("T1")), ("date", text("2026-11-15"))],
            "the meeting set the date",
            None,
        ),
    ];

    let result = align(
        &left,
        &right,
        &spec(&[("thread", "thread")], &[("date", "date")]),
    )
    .unwrap();
    assert_eq!(result.candidates.len(), 2);
    assert_eq!(result.count(Classification::Matched), 1);
    assert_eq!(result.count(Classification::Conflicting), 1);
    let matched = find(&result, Classification::Matched);
    assert_eq!(
        matched[0].right.as_ref().unwrap().provenance.document,
        "mail-1"
    );
    let conflicting = find(&result, Classification::Conflicting);
    assert_eq!(
        conflicting[0].right.as_ref().unwrap().provenance.document,
        "mail-2"
    );
    assert_eq!(conflicting[0].differences[0].right, text("2026-11-15"));
    // Both right records retain their own provenance; neither is collapsed.
    assert_eq!(
        matched[0].left.as_ref().unwrap().provenance,
        conflicting[0].left.as_ref().unwrap().provenance
    );
}

#[test]
fn missing_author_is_unevaluated_not_left_only_or_right_only() {
    let left = vec![
        record(
            "claims",
            "rev-1",
            "claim-ada",
            &[("author", text("Ada")), ("amount", text("£32"))],
            "Ada paid £32",
            None,
        ),
        record(
            "claims",
            "rev-1",
            "claim-anon",
            &[("amount", text("£40"))],
            "someone paid £40",
            None,
        ),
    ];
    let right = vec![
        record(
            "published",
            "rev-2",
            "pub-ada",
            &[("author", text("Ada")), ("amount", text("£32"))],
            "Ada paid £32",
            None,
        ),
        record(
            "published",
            "rev-2",
            "pub-grace",
            &[("author", text("Grace")), ("amount", text("£99"))],
            "Grace paid £99",
            None,
        ),
        record(
            "published",
            "rev-2",
            "pub-anon",
            &[("amount", text("£50"))],
            "someone paid £50",
            None,
        ),
    ];

    let result = align(
        &left,
        &right,
        &spec(&[("author", "author")], &[("amount", "amount")]),
    )
    .unwrap();
    assert_eq!(result.count(Classification::Matched), 1);
    assert_eq!(result.count(Classification::LeftOnly), 0);
    assert_eq!(result.count(Classification::RightOnly), 1);
    assert_eq!(result.count(Classification::Unevaluated), 2);

    let unevaluated = find(&result, Classification::Unevaluated);
    let left_missing = unevaluated
        .iter()
        .find(|candidate| candidate.left.is_some() && candidate.right.is_none())
        .unwrap();
    assert_eq!(
        left_missing.left.as_ref().unwrap().provenance.document,
        "claim-anon"
    );
    assert!(left_missing.reason.as_ref().unwrap().contains("author"));
    let right_missing = unevaluated
        .iter()
        .find(|candidate| candidate.right.is_some() && candidate.left.is_none())
        .unwrap();
    assert_eq!(
        right_missing.right.as_ref().unwrap().provenance.document,
        "pub-anon"
    );
    assert!(right_missing.reason.as_ref().unwrap().contains("author"));

    let right_only = find(&result, Classification::RightOnly);
    assert_eq!(
        right_only[0].right.as_ref().unwrap().provenance.document,
        "pub-grace"
    );
}

#[test]
fn changed_default_is_a_conflict_with_typed_values() {
    let left = vec![record(
        "docs",
        "rev-1",
        "readme",
        &[("name", text("repeat_penalty")), ("default", number("1.1"))],
        "`repeat_penalty`: Default: `1.1`",
        anchor(28, 31, "1.1"),
    )];
    let right = vec![record(
        "code",
        "rev-1",
        "server.cpp",
        &[
            ("name", text("repeat_penalty")),
            ("default", number("1.00")),
        ],
        "float penalty_repeat = 1.00f;",
        anchor(23, 27, "1.00"),
    )];

    let result = align(
        &left,
        &right,
        &spec(&[("name", "name")], &[("default", "default")]),
    )
    .unwrap();
    assert_eq!(result.count(Classification::Conflicting), 1);
    let candidate = &result.candidates[0];
    assert_eq!(candidate.classification, Classification::Conflicting);
    assert_eq!(candidate.differences.len(), 1);
    assert_eq!(candidate.differences[0].left, number("1.1"));
    assert_eq!(candidate.differences[0].right, number("1.00"));
    // Both exact anchors remain attached to their own record.
    assert_eq!(
        candidate.left.as_ref().unwrap().anchor,
        anchor(28, 31, "1.1")
    );
    assert_eq!(
        candidate.right.as_ref().unwrap().anchor,
        anchor(23, 27, "1.00")
    );
}

#[test]
fn equal_text_from_different_records_keeps_separate_provenance() {
    let quote = "The default is 4.";
    let left = vec![record(
        "claims",
        "rev-1",
        "claim-1",
        &[("claim", text("default")), ("value", text("4"))],
        quote,
        anchor(0, 17, quote),
    )];
    let right = vec![
        record(
            "code",
            "rev-1",
            "code-a",
            &[("claim", text("default")), ("value", text("4"))],
            quote,
            anchor(0, 17, quote),
        ),
        record(
            "code",
            "rev-2",
            "code-b",
            &[("claim", text("default")), ("value", text("4"))],
            quote,
            anchor(0, 17, quote),
        ),
    ];

    let result = align(
        &left,
        &right,
        &spec(&[("claim", "claim")], &[("value", "value")]),
    )
    .unwrap();
    assert_eq!(result.count(Classification::Matched), 2);
    let mut right_provenance: Vec<_> = result
        .candidates
        .iter()
        .map(|candidate| {
            let right = candidate.right.as_ref().unwrap();
            (
                right.provenance.document.clone(),
                right.provenance.at.clone(),
            )
        })
        .collect();
    right_provenance.sort();
    assert_eq!(
        right_provenance,
        vec![
            ("code-a".to_owned(), pin("code", "rev-1")),
            ("code-b".to_owned(), pin("code", "rev-2")),
        ]
    );
    // Equal quote text does not merge the records: both anchors stay exact
    // and each candidate carries its own provenance.
    for candidate in &result.candidates {
        assert_eq!(
            candidate.left.as_ref().unwrap().anchor,
            anchor(0, 17, quote)
        );
        assert_eq!(
            candidate.right.as_ref().unwrap().anchor,
            anchor(0, 17, quote)
        );
        assert_ne!(
            candidate.left.as_ref().unwrap().provenance,
            candidate.right.as_ref().unwrap().provenance
        );
    }
}

#[test]
fn field_only_alignment_invents_no_quotation_and_bad_anchors_are_refused() {
    let left = vec![record(
        "claims",
        "rev-1",
        "field-only",
        &[("name", text("feature")), ("state", text("on"))],
        "feature is on",
        None,
    )];
    let right = vec![record(
        "code",
        "rev-1",
        "quoted",
        &[("name", text("feature")), ("state", text("on"))],
        "enabled = true",
        anchor(0, 7, "enabled"),
    )];
    let result = align(
        &left,
        &right,
        &spec(&[("name", "name")], &[("state", "state")]),
    )
    .unwrap();
    assert_eq!(result.count(Classification::Matched), 1);
    let candidate = &result.candidates[0];
    let left_side = candidate.left.as_ref().unwrap();
    let right_side = candidate.right.as_ref().unwrap();
    assert_eq!(left_side.anchor, None);
    assert_eq!(right_side.anchor, anchor(0, 7, "enabled"));
    assert_eq!(left_side.fields.get("state"), Some(&text("on")));
    let serialized = serde_json::to_value(candidate).unwrap();
    assert!(serialized["left"].get("anchor").is_none());
    assert_eq!(serialized["right"]["anchor"]["quote"], "enabled");

    let invented = vec![record(
        "claims",
        "rev-1",
        "bad",
        &[("name", text("feature"))],
        "enabled = true",
        anchor(0, 8, "invented"),
    )];
    assert!(matches!(
        align(
            &invented,
            &right,
            &spec(&[("name", "name")], &[("state", "state")])
        ),
        Err(Refusal::Invalid(_))
    ));

    let inconsistent = vec![record(
        "claims",
        "rev-1",
        "bad",
        &[("name", text("feature"))],
        "enabled = true",
        anchor(0, 2, "enabled"),
    )];
    assert!(matches!(
        align(
            &inconsistent,
            &right,
            &spec(&[("name", "name")], &[("state", "state")])
        ),
        Err(Refusal::Invalid(_))
    ));

    let past_end = vec![record(
        "claims",
        "rev-1",
        "bad",
        &[("name", text("feature"))],
        "short",
        anchor(3, 8, "short"),
    )];
    assert!(matches!(
        align(
            &past_end,
            &right,
            &spec(&[("name", "name")], &[("state", "state")])
        ),
        Err(Refusal::Invalid(_))
    ));

    // Unicode scalar offsets, not byte offsets, locate the exact quote.
    let unicode = vec![record(
        "claims",
        "rev-1",
        "unicode",
        &[("name", text("feature")), ("state", text("on"))],
        "Å🚋 cost £32",
        anchor(1, 2, "🚋"),
    )];
    let right_unicode = vec![record(
        "code",
        "rev-1",
        "unicode-code",
        &[("name", text("feature")), ("state", text("on"))],
        "Å🚋 cost £32",
        anchor(1, 2, "🚋"),
    )];
    let result = align(
        &unicode,
        &right_unicode,
        &spec(&[("name", "name")], &[("state", "state")]),
    )
    .unwrap();
    assert_eq!(result.count(Classification::Matched), 1);
}

#[test]
fn typed_values_normalise_numbers_and_distinguish_types() {
    let left = vec![
        record(
            "left",
            "rev-1",
            "l-number",
            &[("name", text("a")), ("default", number("1.0"))],
            "",
            None,
        ),
        record(
            "left",
            "rev-1",
            "l-type",
            &[("name", text("b")), ("default", text("1.0"))],
            "",
            None,
        ),
        record(
            "left",
            "rev-1",
            "l-switch",
            &[("name", text("c")), ("default", Value::Bool(true))],
            "",
            None,
        ),
        record(
            "left",
            "rev-1",
            "l-bool-text",
            &[("name", text("d")), ("default", Value::Bool(true))],
            "",
            None,
        ),
    ];
    let right = vec![
        record(
            "right",
            "rev-1",
            "r-number",
            &[("name", text("a")), ("default", number("1.00"))],
            "",
            None,
        ),
        record(
            "right",
            "rev-1",
            "r-type",
            &[("name", text("b")), ("default", number("1.0"))],
            "",
            None,
        ),
        record(
            "right",
            "rev-1",
            "r-switch",
            &[("name", text("c")), ("default", Value::Bool(true))],
            "",
            None,
        ),
        record(
            "right",
            "rev-1",
            "r-bool-text",
            &[("name", text("d")), ("default", text("true"))],
            "",
            None,
        ),
    ];
    let result = align(
        &left,
        &right,
        &spec(&[("name", "name")], &[("default", "default")]),
    )
    .unwrap();
    assert_eq!(result.count(Classification::Matched), 2);
    assert_eq!(result.count(Classification::Conflicting), 2);
    for candidate in find(&result, Classification::Conflicting) {
        let left_field = candidate.left.as_ref().unwrap().fields["name"].clone();
        assert!(matches!(
            left_field,
            Value::Text(ref name) if name == "b" || name == "d"
        ));
    }
    assert_eq!(number("  +01.50 "), number("1.5"));
    assert!(Value::number("1e3").is_err());
    assert!(Value::number("abc").is_err());
    assert!(Value::number("1.").is_err());
}

#[test]
fn missing_compared_value_is_unevaluated_and_reorder_is_deterministic() {
    let left = vec![
        record(
            "left",
            "rev-1",
            "l-paired",
            &[("name", text("threads")), ("default", number("4"))],
            "",
            None,
        ),
        record(
            "left",
            "rev-1",
            "l-lonely",
            &[("name", text("lonely"))],
            "",
            None,
        ),
    ];
    let right = vec![
        record(
            "right",
            "rev-1",
            "r-paired",
            &[("name", text("threads"))],
            "",
            None,
        ),
        record(
            "right",
            "rev-1",
            "r-other",
            &[("name", text("other")), ("default", number("8"))],
            "",
            None,
        ),
    ];
    let alignment_spec = spec(&[("name", "name")], &[("default", "default")]);
    let result = align(&left, &right, &alignment_spec).unwrap();
    assert_eq!(result.count(Classification::Unevaluated), 2);
    assert_eq!(result.count(Classification::LeftOnly), 0);
    assert_eq!(result.count(Classification::RightOnly), 1);
    let unevaluated = find(&result, Classification::Unevaluated);
    let paired = unevaluated
        .iter()
        .find(|candidate| candidate.left.is_some() && candidate.right.is_some())
        .unwrap();
    assert!(paired.reason.as_ref().unwrap().contains("default"));
    assert_eq!(
        paired.left.as_ref().unwrap().provenance.document,
        "l-paired"
    );
    assert_eq!(
        paired.right.as_ref().unwrap().provenance.document,
        "r-paired"
    );
    let lonely = unevaluated
        .iter()
        .find(|candidate| candidate.left.is_some() && candidate.right.is_none())
        .unwrap();
    assert!(lonely.reason.as_ref().unwrap().contains("default"));

    let mut left_rev = left.clone();
    left_rev.reverse();
    let mut right_rev = right.clone();
    right_rev.reverse();
    assert_eq!(
        align(&left_rev, &right_rev, &alignment_spec).unwrap(),
        result
    );
}

#[test]
fn refuses_duplicate_ids_unknown_fields_and_malformed_specs() {
    let left = vec![
        record(
            "left",
            "rev-1",
            "same",
            &[("name", text("a")), ("default", number("1"))],
            "",
            None,
        ),
        record(
            "left",
            "rev-1",
            "same",
            &[("name", text("b")), ("default", number("2"))],
            "",
            None,
        ),
    ];
    let right = vec![record(
        "right",
        "rev-1",
        "other",
        &[("name", text("a")), ("default", number("1"))],
        "",
        None,
    )];
    let valid = spec(&[("name", "name")], &[("default", "default")]);
    assert!(matches!(
        align(&left, &right, &valid),
        Err(Refusal::Invalid(_))
    ));

    let left = vec![record(
        "left",
        "rev-1",
        "only",
        &[("name", text("a")), ("default", number("1"))],
        "",
        None,
    )];
    let right = vec![record(
        "right",
        "rev-1",
        "other",
        &[("name", text("a")), ("default", number("1"))],
        "",
        None,
    )];
    assert!(matches!(
        align(&left, &right, &spec(&[("nope", "name")], &[("default", "default")])),
        Err(Refusal::Unknown(field)) if field == "nope"
    ));
    assert!(matches!(
        align(&left, &right, &spec(&[("name", "name")], &[("default", "nope")])),
        Err(Refusal::Unknown(field)) if field == "nope"
    ));
    assert!(matches!(
        align(&left, &right, &spec(&[], &[("default", "default")])),
        Err(Refusal::Invalid(_))
    ));
    assert!(matches!(
        align(&left, &right, &spec(&[("name", "name")], &[])),
        Err(Refusal::Invalid(_))
    ));
    assert!(matches!(
        align(
            &left,
            &right,
            &spec(&[("name", "name")], &[("name", "default")])
        ),
        Err(Refusal::Invalid(_))
    ));
    assert!(matches!(
        align(
            &left,
            &right,
            &spec(&[("name", "name")], &[("default", "")])
        ),
        Err(Refusal::Invalid(_))
    ));
    let blank = vec![Record {
        provenance: Provenance {
            at: pin("left", "rev-1"),
            document: "".into(),
            origin: "x.md".into(),
            custody: Custody::Public,
        },
        fields: fields(&[("name", text("a")), ("default", number("1"))]),
        text: String::new(),
        anchor: None,
    }];
    assert!(matches!(
        align(&blank, &right, &valid),
        Err(Refusal::Invalid(_))
    ));
}
