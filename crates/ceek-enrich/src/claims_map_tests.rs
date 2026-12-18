// SPDX-License-Identifier: AGPL-3.0-or-later
//! The claims map (`claims_map.rs`) on a small atlas: three subjects whose
//! claims lie in three regions of meaning.
use std::collections::HashMap;

use serde_json::{Value, json};

use super::{Options, build, layout};

/// Claim `k` of subject `s` (0..3): a vector near the subject's own corner of
/// an 8-dimensional space, deterministic.
fn vector(s: usize, k: usize) -> Vec<f32> {
    (0..8)
        .map(|d| if d == s * 2 { 1.0 } else { 0.0 } + ((k * 7 + d * 3) % 5) as f32 * 0.02)
        .collect()
}

const PEOPLE: [(&str, &str); 3] = [
    ("e-russell", "Bertrand Russell"),
    ("e-strawson", "Peter Strawson"),
    ("e-kant", "Kant"),
];

fn claim(id: &str, s: usize, doc: &str, stance: &str, theory: &str, quote: &str) -> Value {
    json!({
        "id": id, "kind": "view", "subject": PEOPLE[s].0, "subject_name": PEOPLE[s].1,
        "document_id": doc, "quote": quote,
        "fields": {"stance": {"value": stance}, "theory": {"value": theory}}
    })
}

/// Six claims a subject, its documents two sections of its own page; then two
/// Strawson claims that reject: one names Russell's view, one only lists
/// names beside each other.
fn atlas() -> (Value, HashMap<String, Vec<f32>>) {
    let mut claims = Vec::new();
    let mut vectors = HashMap::new();
    for s in 0..3 {
        for k in 0..6 {
            let id = format!("c{s}{k}");
            let doc = format!("https://example.org/entries/topic-{s}/#section-{}", k % 2);
            claims.push(claim(&id, s, &doc, "holds", "a view", "They hold a view."));
            vectors.insert(id, vector(s, k));
        }
    }
    claims.push(claim(
        "r1",
        1,
        "https://example.org/entries/topic-1/#section-0",
        "rejects",
        "Russell's theory of descriptions",
        "Strawson rejects Russell’s theory of descriptions.",
    ));
    vectors.insert("r1".into(), vector(1, 7));
    claims.push(claim(
        "r2",
        1,
        "https://example.org/entries/topic-1/#section-1",
        "rejects",
        "the view that names are disguised descriptions",
        "Strawson, like Kant and Russell, rejects it.",
    ));
    vectors.insert("r2".into(), vector(1, 8));
    // A claim with no vector, and one with no subject.
    claims.push(claim(
        "nv",
        0,
        "https://example.org/entries/topic-0/#section-0",
        "holds",
        "x",
        "x",
    ));
    let mut unresolved = claim(
        "ns",
        0,
        "https://example.org/entries/topic-0/#section-0",
        "holds",
        "x",
        "x",
    );
    unresolved["subject"] = Value::Null;
    vectors.insert("ns".into(), vector(0, 9));
    claims.push(unresolved);
    (
        json!({"format": "cec-atlas/1", "corpus": "t", "atoms_sha256": "0", "claims": claims}),
        vectors,
    )
}

fn options() -> Options {
    Options {
        colour: Some("stance".into()),
        text: Some("theory".into()),
        against: Some(("stance".into(), vec!["rejects".into(), "criticizes".into()])),
        ..Options::default()
    }
}

/// The map without its places: claims' coordinates and people's centres.
fn unplaced(mut m: Value) -> Value {
    for c in m["claims"].as_array_mut().unwrap() {
        c[0] = Value::Null;
        c[1] = Value::Null;
    }
    for p in m["people"].as_array_mut().unwrap() {
        p["x"] = Value::Null;
        p["y"] = Value::Null;
    }
    m
}

#[test]
fn the_same_graph_gives_the_same_map_but_for_the_places() {
    // bhtsne draws its neighbour search's vantage points from the system's
    // entropy, so the places may differ between runs; nothing else may.
    let (a, v) = atlas();
    let one = build(&a, &HashMap::new(), &v, &options()).unwrap();
    let two = build(&a, &HashMap::new(), &v, &options()).unwrap();
    assert_eq!(unplaced(one), unplaced(two));
}

#[test]
fn claims_of_one_region_of_meaning_lie_together() {
    let vs: Vec<Vec<f32>> = (0..3)
        .flat_map(|s| (0..10).map(move |k| vector(s, k)))
        .collect();
    let refs: Vec<&[f32]> = vs.iter().map(Vec::as_slice).collect();
    let xy = layout(&refs);
    let centre = |s: usize| {
        let pts = &xy[s * 10..s * 10 + 10];
        (
            pts.iter().map(|p| p[0]).sum::<f64>() / 10.0,
            pts.iter().map(|p| p[1]).sum::<f64>() / 10.0,
        )
    };
    let dist = |a: (f64, f64), b: (f64, f64)| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
    let within: f64 = (0..3)
        .map(|s| {
            xy[s * 10..s * 10 + 10]
                .iter()
                .map(|p| dist((p[0], p[1]), centre(s)))
                .sum::<f64>()
                / 10.0
        })
        .sum::<f64>()
        / 3.0;
    let between =
        (dist(centre(0), centre(1)) + dist(centre(1), centre(2)) + dist(centre(0), centre(2)))
            / 3.0;
    assert!(between > 2.0 * within, "between {between} within {within}");
}

#[test]
fn a_claim_is_grouped_by_its_documents_field_or_else_by_its_page() {
    let (a, v) = atlas();
    let by_page = build(&a, &HashMap::new(), &v, &options()).unwrap();
    assert_eq!(
        by_page["groups"],
        json!(["topic 0", "topic 1", "topic 2"]),
        "{}",
        by_page["groups"]
    );
    let titled: HashMap<String, String> = (0..2)
        .map(|k| {
            (
                format!("https://example.org/entries/topic-1/#section-{k}"),
                "Peter Frederick Strawson".to_string(),
            )
        })
        .collect();
    let by_field = build(&a, &titled, &v, &options()).unwrap();
    assert!(
        by_field["groups"]
            .as_array()
            .unwrap()
            .contains(&json!("Peter Frederick Strawson"))
    );
}

#[test]
fn claims_with_no_subject_or_no_vector_are_counted_not_drawn() {
    let (a, v) = atlas();
    let m = build(&a, &HashMap::new(), &v, &options()).unwrap();
    assert_eq!(m["claims"].as_array().unwrap().len(), 20);
    assert_eq!(m["left_out"], json!({"no_subject": 1, "no_vector": 1}));
}

#[test]
fn a_line_runs_to_the_one_whose_view_is_named_not_to_names_beside_the_subjects() {
    let (a, v) = atlas();
    let m = build(&a, &HashMap::new(), &v, &options()).unwrap();
    let name = |i: &Value| m["people"][i.as_u64().unwrap() as usize]["name"].clone();
    let lines: Vec<(Value, Value)> = m["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| (name(&l[0]), name(&l[1])))
        .collect();
    assert_eq!(
        lines,
        vec![(json!("Peter Strawson"), json!("Bertrand Russell"))],
        "{lines:?}"
    );
    // "like Kant and Russell" names no one opposed, and Kant, a one-word name
    // of four letters, is drawn to only when named so.
    assert_eq!(m["lines"][0][2].as_array().unwrap().len(), 1);
}
