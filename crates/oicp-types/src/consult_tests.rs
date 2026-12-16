// SPDX-License-Identifier: AGPL-3.0-or-later
//! `consult:facts` (zoracite c12-stages-facts; orders/c11-fundamentals
//! ARCHITECTURE §7): a consideration may carry the facts its readings
//! found, and one without them reads and writes the bytes it had.
use super::*;
use serde_json::{json, Value};

/// A consideration as a host before `consult:facts` wrote it, members in
/// the order the type writes them.
const OLD: &str = concat!(
    r#"{"step":{"start":0,"end":39},"#,
    r#""span":{"corpus_id":"lib","document":{"text_sha256":"d7750615af90773ff3c7808e445c4c4b1987a33bf3077e7a41a176aa50da6faa","#,
    r#""extractor":"plaintext@1","source":{"id":"constitution1787","sha256":"d7750615af90773ff3c7808e445c4c4b1987a33bf3077e7a41a176aa50da6faa"}},"#,
    r#""start":94,"end":121,"exact":"insure domestic Tranquility","prefix":"Justice, ","suffix":", provide"},"#,
    r#""relation":"nuances","stance":"author","words":{"consider":"Have you considered it?","why":"It limits it."},"#,
    r#""strength":2,"second":{"relation":"contradicts","stance":"author"}}"#
);

fn facts() -> Value {
    json!({
        "bearing": "same_point",
        "holding": "other_answer",
        "evidence": {"step": {"start": 3, "end": 9}, "passage": {"start": 94, "end": 121}},
        "limit": {"start": 100, "end": 110},
        "voice": "paratext",
        "source": true,
        "verified": {"falsified": {"span": {"start": 96, "end": 99}}},
        "p_right": {
            "p": 0.83,
            "calibration": {"consulter_rev": "0123456789ab", "fit_set": "h42", "judge": "j1"}
        }
    })
}

fn with(name: &str, value: Value) -> Value {
    let mut consideration: Value = serde_json::from_str(OLD).unwrap();
    consideration[name] = value;
    consideration
}

#[test]
fn a_consideration_without_facts_reads_and_writes_its_old_bytes() {
    let read: Consideration = serde_json::from_str(OLD).unwrap();
    assert_eq!(read.facts, None);
    assert_eq!(read.second_facts, None);
    assert_eq!(serde_json::to_string(&read).unwrap(), OLD);
}

#[test]
fn a_consideration_with_facts_writes_them_back_as_it_read_them() {
    let wire = with("facts", facts());
    let wire = {
        let mut wire = wire;
        wire["second_facts"] = json!({"bearing": "unrelated", "voice": "author"});
        wire
    };
    let read: Consideration = serde_json::from_value(wire.clone()).unwrap();
    let facts = read.facts.clone().expect("facts read");
    assert_eq!(facts.bearing, Bearing::SamePoint);
    assert_eq!(facts.holding, Some(Holding::OtherAnswer));
    assert_eq!(facts.voice, Voice::Paratext);
    assert_eq!(
        facts.verified,
        Some(Verified::Falsified {
            span: Range { start: 96, end: 99 }
        })
    );
    assert_eq!(
        facts
            .p_right
            .as_ref()
            .map(|p| p.calibration.fit_set.as_str()),
        Some("h42")
    );
    let second = read
        .second_facts
        .clone()
        .expect("the second reading's facts read");
    assert_eq!(
        (second.bearing, second.holding, second.evidence),
        (Bearing::Unrelated, None, None)
    );
    assert_eq!(serde_json::to_value(&read).unwrap(), wire);
}

/// Every axis is a closed set: a value outside it is an error, never a
/// default.
#[test]
fn every_axis_is_closed_and_snake_case() {
    for (axis, value) in [
        ("bearing", "same-point"),
        ("holding", "most"),
        ("voice", "narrator"),
        ("verified", "maybe"),
    ] {
        let mut facts = facts();
        facts[axis] = json!(value);
        let read = serde_json::from_value::<Consideration>(with("facts", facts));
        assert!(read.is_err(), "{axis}: {value} read as {read:?}");
    }
    let names = |values: Vec<Value>| {
        values
            .into_iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(
            [
                Bearing::Unrelated,
                Bearing::SameSubject,
                Bearing::AnotherSide,
                Bearing::SamePoint,
                Bearing::NotSamePoint
            ]
            .iter()
            .map(|b| serde_json::to_value(b).unwrap())
            .collect()
        ),
        [
            r#""unrelated""#,
            r#""same_subject""#,
            r#""another_side""#,
            r#""same_point""#,
            r#""not_same_point""#
        ]
    );
    assert_eq!(
        names(
            [
                Holding::Fully,
                Holding::Part,
                Holding::Negation,
                Holding::OtherAnswer
            ]
            .iter()
            .map(|h| serde_json::to_value(h).unwrap())
            .collect()
        ),
        [
            r#""fully""#,
            r#""part""#,
            r#""negation""#,
            r#""other_answer""#
        ]
    );
    assert_eq!(
        serde_json::to_value(Verified::CouldNotJudge).unwrap(),
        json!("could_not_judge")
    );
    assert_eq!(
        serde_json::to_value(Verified::Confirmed).unwrap(),
        json!("confirmed")
    );
    assert_eq!(
        serde_json::to_value(Verified::Disagreed).unwrap(),
        json!("disagreed")
    );
}

/// `consult:facts` is a registered feature string: a host advertising it
/// may send `facts`, one that does not never does.
#[test]
fn consult_facts_is_a_registered_feature() {
    assert_eq!(crate::manifest::features::CONSULT_FACTS, "consult:facts");
    assert!(crate::manifest::features::is_valid("consult:facts"));
}

/// A consideration's provenance (zoracite c12-stages-skeleton): one entry
/// per stage, the stopping stage's `why` closed; absent, the bytes are what
/// they were (`a_consideration_without_facts_reads_and_writes_its_old_bytes`).
#[test]
fn provenance_reads_and_writes_as_it_was_given_and_its_why_is_closed() {
    let entries = json!([
        {"stage": "step", "adapter": "statements", "rev": "0123456789ab", "calls": 1, "tokens_in": 9, "tokens_out": 3},
        {"stage": "keep", "adapter": "by_policy", "rev": "ba9876543210", "why": "cut"}
    ]);
    let wire = with("provenance", entries.clone());
    let read: Consideration = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(read.provenance.len(), 2);
    assert_eq!(read.provenance[0].calls, 1);
    assert_eq!(read.provenance[1].why, Some(Why::Cut));
    assert_eq!(serde_json::to_value(&read).unwrap(), wire);
    let mut unknown = entries;
    unknown[1]["why"] = json!("because");
    assert!(serde_json::from_value::<Consideration>(with("provenance", unknown)).is_err());
}

/// The shared fixture of the compatibility table (zoracite
/// c12-stages-skeleton, T11): facts → `Option<Relation>`. Every row's facts
/// are the wire's, read and written back byte for byte, and its relation is
/// one the wire knows, or `null`: the facts define none, and a client that
/// reads no facts is not given the consideration.
#[test]
fn the_compatibility_fixture_is_facts_on_the_wire() {
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/consult_facts_labels.json")).unwrap();
    let rows = fixture["rows"].as_array().unwrap();
    assert!(!rows.is_empty());
    for row in rows {
        let facts: Facts = serde_json::from_value(row["facts"].clone()).unwrap();
        assert_eq!(serde_json::to_value(&facts).unwrap(), row["facts"]);
        assert_eq!(row.as_object().unwrap().len(), 2, "{row}");
        serde_json::from_value::<Option<Relation>>(row["relation"].clone()).unwrap();
    }
}

/// Under `consult:facts` a consideration may carry no relation and no
/// stance (zoracite c12-stages-skeleton): absent, the facts define none.
/// A consideration that carries them writes the bytes it had.
#[test]
fn a_facts_consideration_may_carry_no_relation_or_stance() {
    let mut wire = with("facts", facts());
    let object = wire.as_object_mut().unwrap();
    object.remove("relation");
    object.remove("stance");
    let read: Consideration = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!((read.relation, read.stance), (None, None));
    assert_eq!(serde_json::to_value(&read).unwrap(), wire);
    let old: Consideration = serde_json::from_str(OLD).unwrap();
    assert_eq!(old.relation, Some(Relation::Nuances));
    assert_eq!(serde_json::to_string(&old).unwrap(), OLD);
}

/// A reply's revisions, and a calibration's truth rev, read and written
/// as given; absent, as before.
#[test]
fn revs_and_a_calibrations_truth_rev_are_additive() {
    let revs = json!({"truth": "0123456789ab", "volume": "ba9876543210"});
    let read: Revs = serde_json::from_value(revs.clone()).unwrap();
    assert_eq!(serde_json::to_value(&read).unwrap(), revs);
    let mut f = facts();
    f["p_right"]["calibration"]["truth_rev"] = json!("0123456789ab");
    let read: Facts = serde_json::from_value(f.clone()).unwrap();
    let calibration = &read.p_right.as_ref().unwrap().calibration;
    assert_eq!(calibration.truth_rev.as_deref(), Some("0123456789ab"));
    assert_eq!(serde_json::to_value(&read).unwrap(), f);
    let read: Facts = serde_json::from_value(facts()).unwrap();
    assert_eq!(read.p_right.unwrap().calibration.truth_rev, None);
}
