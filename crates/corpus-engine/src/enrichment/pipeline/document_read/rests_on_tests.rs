// SPDX-License-Identifier: AGPL-3.0-or-later
use serde_json::{json, Map, Value};

use super::ungrounded_by_fields;

/// A message body that greets Lee and names no one else.
const BODY: &str = "Lee, can you send the draft by Friday?";

fn meta(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap()
}

#[test]
fn one_addressee_grounds_a_reference_its_quote_does_not_name() {
    let m = meta(json!({"to": "lee.park@example.org; Park, Lee </O=ORG/CN=LPARK>"}));
    assert_eq!(
        ungrounded_by_fields(&m, &["to"], "Lee", &[], "", BODY),
        None
    );
    assert_eq!(
        ungrounded_by_fields(&m, &["to"], "lee.park@example.org", &[], "", BODY),
        None
    );
}

#[test]
fn a_person_the_fields_do_not_list_is_refused() {
    let m = meta(json!({"to": "lee.park@example.org"}));
    let why = ungrounded_by_fields(&m, &["to", "cc"], "Sam Ortiz", &[], "Sam", BODY).unwrap();
    assert!(why.contains("do not list it"), "{why}");
}

#[test]
fn several_addressees_and_words_naming_none_are_refused_not_guessed() {
    let m = meta(json!({"to": "lee.park@example.org, sam.ortiz@example.org"}));
    let why = ungrounded_by_fields(&m, &["to"], "Lee Park", &[], "", BODY).unwrap();
    assert!(why.contains("lists 2 people"), "{why}");
}

#[test]
fn several_addressees_and_a_greeting_naming_one_ground_that_one() {
    let m = meta(json!({"to": "lee.park@example.org, sam.ortiz@example.org"}));
    assert_eq!(
        ungrounded_by_fields(&m, &["to"], "Lee Park", &[], "Lee", BODY),
        None
    );
    // The greeting must name the reference's person, not another listed one.
    assert!(ungrounded_by_fields(&m, &["to"], "Lee Park", &[], "Sam", BODY).is_some());
}

#[test]
fn people_across_several_declared_fields_are_counted_together() {
    let m = meta(json!({"to": "lee.park@example.org", "cc": "sam.ortiz@example.org"}));
    assert!(ungrounded_by_fields(&m, &["to", "cc"], "Lee", &[], "", BODY).is_some());
    assert_eq!(
        ungrounded_by_fields(&m, &["to"], "Lee", &[], "", BODY),
        None
    );
}

#[test]
fn a_list_whose_people_cannot_be_counted_grounds_only_what_its_words_name() {
    let m = meta(json!({"to": "All Staff@ORG"}));
    assert!(ungrounded_by_fields(&m, &["to"], "All Staff", &[], "", BODY).is_some());
}

#[test]
fn a_document_without_the_fields_refuses_naming_them() {
    let m = meta(json!({"from": "lee.park@example.org"}));
    let why = ungrounded_by_fields(&m, &["to", "cc"], "Lee", &[], "", BODY).unwrap();
    assert!(why.contains("to, cc"), "{why}");
}

#[test]
fn the_particulars_other_names_count() {
    let m = meta(json!({"to": "lpark@example.org; Park, Lee </O=ORG/CN=LPARK>"}));
    assert_eq!(
        ungrounded_by_fields(
            &m,
            &["to"],
            "the director",
            &["Lee Park".to_string()],
            "",
            BODY
        ),
        None
    );
}

#[test]
fn a_name_only_the_metadata_carries_is_no_greeting() {
    let m = meta(json!({"to": "lee.park@example.org, sam.ortiz@example.org"}));
    let why = ungrounded_by_fields(&m, &["to"], "Sam Ortiz", &[], "Sam Ortiz", BODY).unwrap();
    assert!(why.contains("lists 2 people"), "{why}");
}
