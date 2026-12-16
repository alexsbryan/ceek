// SPDX-License-Identifier: AGPL-3.0-or-later
//! The composition root (zoracite c12-stages-skeleton): the knobs' defaults
//! are today's constants, so every legacy rev is the one it was; what a host
//! names is validated whole; the legacy profile is frozen; and a request
//! names no profile, adapter or knob.
use super::*;
use crate::consult::extract::{consulter_prompts, consulter_reading, STAGE_READING};
use crate::consult::READING;
use oicp_types::consult::{Bearing, ConsultRequest, Holding};

#[test]
fn the_knobs_default_to_todays_constants_so_every_legacy_rev_is_unchanged() {
    let k = Knobs::default();
    assert_eq!(
        k.reading(),
        READING,
        "READING, name for name, value for value"
    );
    assert_eq!(k.stage_reading(), STAGE_READING);
    assert_eq!(
        super::super::extract::consulter_reading_at(&k),
        consulter_reading()
    );
    assert_eq!(
        Host::default().consulter_rev(),
        revision(&consulter_prompts(), &consulter_reading()),
        "the consulter a legacy reply names"
    );
    assert_eq!(Host::of("", "", "").unwrap(), Host::default());
    assert_eq!(Host::of("legacy", " ", "{}").unwrap(), Host::default());
    assert_eq!(k.keep, super::super::KEEP_FACE + super::super::KEEP_CITE);
    assert_eq!(
        k.verification_policy,
        [
            FactPattern {
                bearing: Some(Bearing::SamePoint),
                ..FactPattern::default()
            },
            FactPattern {
                bearing: Some(Bearing::AnotherSide),
                ..FactPattern::default()
            }
        ],
        "T8's held default: the same point, then another side"
    );
    assert_eq!(k.budget_calls, None, "no cap by default");
}

#[test]
fn a_knob_moved_moves_the_revs_that_read_it_and_no_other() {
    let base = Host::default();
    let moved = Host::of("", "", r#"{"top": 17}"#).unwrap();
    assert_eq!(moved.knobs.top, 17);
    assert_eq!(
        moved.knobs.per_step,
        super::super::PER_STEP,
        "the rest default"
    );
    assert_ne!(moved.consulter_rev(), base.consulter_rev());
    let (a, b) = (base.graph.revs(&base.knobs), moved.graph.revs(&moved.knobs));
    let changed: Vec<&str> = a
        .iter()
        .zip(&b)
        .filter(|(x, y)| x.rev != y.rev)
        .map(|(x, _)| x.stage)
        .collect();
    assert_eq!(changed, ["retrieve"], "only the stage that reads TOP");

    let facts = Host::of("facts", "", "").unwrap();
    let primed = Host::of(
        "facts",
        "",
        r#"{"verification_policy": [{"bearing": "same_point", "holding": "negation"}]}"#,
    )
    .unwrap();
    assert_eq!(
        primed.knobs.verification_policy,
        [FactPattern {
            bearing: Some(Bearing::SamePoint),
            holding: Some(Holding::Negation),
            ..FactPattern::default()
        }]
    );
    let (a, b) = (
        facts.graph.revs(&facts.knobs),
        primed.graph.revs(&primed.knobs),
    );
    let changed: Vec<&str> = a
        .iter()
        .zip(&b)
        .filter(|(x, y)| x.rev != y.rev)
        .map(|(x, _)| x.stage)
        .collect();
    assert_eq!(changed, ["keep"], "a priority is the keep's");
}

#[test]
fn knobs_are_read_whole_or_refused_by_name() {
    for (json, names) in [
        (r#"{"topp": 16}"#, "topp"),
        (r#"{"top": 0}"#, "top"),
        (r#"{"tries": 0}"#, "tries"),
        (r#"{"read_tokens": 5000000000}"#, "read_tokens"),
        (r#"{"budget_calls": 0}"#, "budget_calls"),
        (r#"{"top": -1}"#, "-1"),
        (
            r#"{"verification_policy": [{"relation": "supports"}]}"#,
            "relation",
        ),
        (
            r#"{"verification_policy": [{"bearing": "backs"}]}"#,
            "backs",
        ),
        ("16", KNOBS_ENV),
        (
            r#"{"verification_policy": [{"p_right_at_least": 1.5}]}"#,
            "p_right_at_least",
        ),
    ] {
        let err = Knobs::of_json(json).unwrap_err();
        assert!(
            err.contains(names) && err.contains(KNOBS_ENV),
            "{json}: {err}"
        );
    }
    let k = Knobs::of_json(r#"{"budget_calls": 40, "keep": 3}"#).unwrap();
    assert_eq!((k.budget_calls, k.keep), (Some(40), 3));
}

#[test]
fn the_legacy_profile_is_frozen_and_the_facts_profile_takes_named_adapters() {
    assert!(Host::of("", "bearing=graded", "")
        .unwrap_err()
        .contains("frozen"));
    assert!(Host::of("legacy", "retrieve=legacy", "")
        .unwrap_err()
        .contains("frozen"));
    assert!(Host::of("fact", "", "").unwrap_err().contains(PROFILE_ENV));

    let first = Host::of("facts", "", "").unwrap();
    assert_eq!(first.graph, Graph::Facts(facts::Ports::FIRST));
    let chosen = Host::of(
        "facts",
        " bearing = graded, verify=falsifier,step=map_claim ",
        "",
    )
    .unwrap();
    let Graph::Facts(ports) = chosen.graph else {
        panic!("the facts profile")
    };
    assert_eq!(ports.bearing, facts::Bearing::Graded);
    assert_eq!(ports.verify, facts::Verify::Falsifier);
    assert_eq!(ports.step, facts::StepReader::MapClaim);
    assert_eq!(ports.passage, facts::Ports::FIRST.passage, "the rest first");
    assert_ne!(chosen.consulter_rev(), first.consulter_rev());
    // The whole bearing is the host's to name; the default stays binary.
    assert_eq!(facts::Ports::FIRST.bearing, facts::Bearing::Binary);
    let whole = Host::of("facts", "screen=legacy,bearing=whole", "").unwrap();
    assert_eq!(
        whole.graph,
        Graph::Facts(facts::Ports {
            screen: stages::Screen::Legacy,
            bearing: facts::Bearing::Whole,
            ..facts::Ports::FIRST
        })
    );
    assert_ne!(whole.consulter_rev(), first.consulter_rev());

    for (choices, says) in [
        ("relate=legacy", "no stage"),
        (
            "bearing=cross_encoder",
            "binary, binary_no_thinking, graded, whole",
        ),
        ("bearing=fake", "binary, binary_no_thinking, graded, whole"),
        ("source=fake", "unknown"),
        ("bearing=graded,bearing=binary", "twice"),
        ("bearing", "stage=adapter"),
    ] {
        let err = Host::of("facts", choices, "").unwrap_err();
        assert!(
            err.contains(says) && err.contains(ADAPTERS_ENV),
            "{choices}: {err}"
        );
    }
}

/// The product never picks a profile (`spec/CONSULT.md` §2): a request has
/// no member that could name a profile, an adapter or a knob, and one that
/// sends such members anyway reads as the request without them.
#[test]
fn a_request_names_no_profile_adapter_or_knob() {
    let full = ConsultRequest {
        text: "t".into(),
        stretch: Some(oicp_types::consult::Range { start: 0, end: 1 }),
        corpora: vec!["c".into()],
        keep: Some(oicp_types::consult::Keep { face: 1, cite: 1 }),
        disagreed: true,
        trace: true,
        facts: true,
        documents: Vec::new(),
        exclude: Vec::new(),
        oicp: None,
    };
    let v = serde_json::to_value(&full).unwrap();
    let mut members: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    members.sort_unstable();
    assert_eq!(
        members,
        [
            "corpora",
            "disagreed",
            "facts",
            "keep",
            "stretch",
            "text",
            "trace"
        ]
    );
    let mut asking = v.clone();
    for (k, x) in [
        ("profile", "facts"),
        ("adapters", "bearing=graded"),
        ("knobs", "{\"top\": 1}"),
    ] {
        asking[k] = serde_json::Value::String(x.into());
    }
    let read: ConsultRequest = serde_json::from_value(asking).unwrap();
    assert_eq!(read, full, "the members are read as nothing");
}
