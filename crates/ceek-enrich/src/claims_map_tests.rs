// SPDX-License-Identifier: AGPL-3.0-or-later
//! The claims map (`claims_map.rs`) on a small atlas: three subjects whose
//! claims lie in three regions of meaning.
use std::collections::HashMap;

use serde_json::{Value, json};

use super::{Options, build, layout, layout_by_group, region_labels, regions_of};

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

/// The map without its places: the claims' coordinates and every centre.
fn unplaced(mut m: Value) -> Value {
    m["claims"]["x"] = Value::Null;
    m["claims"]["y"] = Value::Null;
    for list in ["people", "groups", "regions"] {
        for p in m[list].as_array_mut().unwrap() {
            p["x"] = Value::Null;
            p["y"] = Value::Null;
        }
    }
    m
}

#[test]
fn the_same_graph_gives_the_same_map_but_for_the_places() {
    // bhtsne draws its neighbour search's vantage points from the system's
    // entropy, so the places may differ between runs; nothing else may.
    let (a, v) = atlas();
    let one = build(&a, &HashMap::new(), &v, &options(), &[]).unwrap();
    let two = build(&a, &HashMap::new(), &v, &options(), &[]).unwrap();
    assert_eq!(one.texts, two.texts);
    assert_eq!(unplaced(one.data), unplaced(two.data));
}

/// Mean distance of each set's points to its own centre, and between centres.
fn spread(xy: &[[f64; 2]], sets: usize, each: usize) -> (f64, f64) {
    let centre = |s: usize| {
        let pts = &xy[s * each..s * each + each];
        (
            pts.iter().map(|p| p[0]).sum::<f64>() / each as f64,
            pts.iter().map(|p| p[1]).sum::<f64>() / each as f64,
        )
    };
    let dist = |a: (f64, f64), b: (f64, f64)| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
    let within: f64 = (0..sets)
        .map(|s| {
            xy[s * each..s * each + each]
                .iter()
                .map(|p| dist((p[0], p[1]), centre(s)))
                .sum::<f64>()
                / each as f64
        })
        .sum::<f64>()
        / sets as f64;
    let mut between = 0.0;
    let mut pairs = 0.0;
    for a in 0..sets {
        for b in a + 1..sets {
            between += dist(centre(a), centre(b));
            pairs += 1.0;
        }
    }
    (within, between / pairs)
}

#[test]
fn claims_of_one_region_of_meaning_lie_together() {
    let vs: Vec<Vec<f32>> = (0..3)
        .flat_map(|s| (0..10).map(move |k| vector(s, k)))
        .collect();
    let refs: Vec<&[f32]> = vs.iter().map(Vec::as_slice).collect();
    let (within, between) = spread(&layout(&refs), 3, 10);
    assert!(between > 2.0 * within, "between {between} within {within}");
}

#[test]
fn placed_by_group_a_groups_claims_lie_about_its_place() {
    // Twelve groups of ten claims, the groups in three regions of meaning.
    let vs: Vec<Vec<f32>> = (0..12)
        .flat_map(|g| (0..10).map(move |k| vector(g % 3, g * 10 + k)))
        .collect();
    let refs: Vec<&[f32]> = vs.iter().map(Vec::as_slice).collect();
    let group_of: Vec<usize> = (0..120).map(|k| k / 10).collect();
    let xy = layout_by_group(&refs, &group_of, 12);
    let (within, between) = spread(&xy, 12, 10);
    assert!(between > 2.0 * within, "between {between} within {within}");
}

#[test]
fn groups_near_in_meaning_share_a_region() {
    let vs: Vec<Vec<f32>> = (0..12)
        .flat_map(|g| (0..10).map(move |k| vector(g % 3, g * 10 + k)))
        .collect();
    let refs: Vec<&[f32]> = vs.iter().map(Vec::as_slice).collect();
    let group_of: Vec<usize> = (0..120).map(|k| k / 10).collect();
    let r = regions_of(&refs, &group_of, 12, 3);
    for g in 0..12 {
        assert_eq!(r[g], r[g % 3], "group {g}: {r:?}");
    }
    assert_eq!(r[..3], [0, 1, 2], "{r:?}");
}

#[test]
fn a_region_is_named_by_the_subjects_most_its_own() {
    // Kant: 30 claims in region 0, 6 in region 1. Hegel: 10 in region 0.
    // Hume: 8 in region 1. Smith: 2 in region 1, too few to name it.
    let names: Vec<String> = ["Immanuel Kant", "Hegel", "David Hume", "Adam Smith"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let mut cols: Vec<[usize; 4]> = Vec::new();
    let mut region: Vec<usize> = Vec::new();
    for (s, r, n) in [(0, 0, 30), (0, 1, 6), (1, 0, 10), (2, 1, 8), (3, 1, 2)] {
        for _ in 0..n {
            cols.push([0, s, 0, 0]);
            region.push(r);
        }
    }
    let labels = region_labels(&names, &cols, &|k| region[k], 2);
    assert_eq!(labels, vec!["Kant · Hegel".to_string(), "Hume".to_string()]);
}

#[test]
fn a_claim_is_grouped_by_its_documents_field_or_else_by_its_page() {
    let (a, v) = atlas();
    let names = |m: &Value| -> Vec<Value> {
        m["groups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| g["name"].clone())
            .collect()
    };
    let by_page = build(&a, &HashMap::new(), &v, &options(), &[]).unwrap();
    assert_eq!(
        names(&by_page.data),
        vec![json!("topic 0"), json!("topic 1"), json!("topic 2")]
    );
    let titled: HashMap<String, String> = (0..2)
        .map(|k| {
            (
                format!("https://example.org/entries/topic-1/#section-{k}"),
                "Peter Frederick Strawson".to_string(),
            )
        })
        .collect();
    let by_field = build(&a, &titled, &v, &options(), &[]).unwrap();
    assert!(names(&by_field.data).contains(&json!("Peter Frederick Strawson")));
}

#[test]
fn claims_with_no_subject_or_no_vector_are_counted_not_drawn() {
    let (a, v) = atlas();
    let m = build(&a, &HashMap::new(), &v, &options(), &[]).unwrap();
    assert_eq!(m.data["claims"]["x"].as_array().unwrap().len(), 20);
    assert_eq!(m.data["left_out"], json!({"no_subject": 1, "no_vector": 1}));
    // No regions for three groups: every text in the one shard, in claim order.
    assert_eq!(m.data["texts"], json!(1));
    let rows = m.texts[0].as_array().unwrap();
    assert_eq!(rows.len(), 20);
    assert_eq!(
        rows[18],
        json!([
            18,
            "Russell's theory of descriptions",
            "Strawson rejects Russell’s theory of descriptions."
        ])
    );
}

#[test]
fn a_line_runs_to_the_one_whose_view_is_named_not_to_names_beside_the_subjects() {
    let (a, v) = atlas();
    let m = build(&a, &HashMap::new(), &v, &options(), &[])
        .unwrap()
        .data;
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

#[test]
fn an_answer_plays_as_its_sentences_with_the_claims_each_cites() {
    let (a, v) = atlas();
    let token = |kind: &str, claim: &str| json!({"token": format!("cite:t:{kind}:0:{claim}")});
    let answer = json!({
        "format": "cec-answer/1", "corpus": "t", "question": "Who rejects Russell?",
        "snapshot": {"atoms_sha256": "0"},
        "sentences": [
            {"text": "Strawson rejects Russell's theory.", "citations": [token("atlas", "r1"), token("atlas", "r1")]},
            {"text": "Not drawn.", "citations": [token("atlas", "nv"), token("archive", "c00")]}
        ]
    });
    let m = build(&a, &HashMap::new(), &v, &options(), &[answer.clone()])
        .unwrap()
        .data;
    assert_eq!(m["tours"][0]["question"], "Who rejects Russell?");
    assert_eq!(m["tours"][0]["sentences"][0]["claims"], json!([18]));
    assert_eq!(
        m["tours"][0]["sentences"][1],
        json!({"text": "Not drawn.", "claims": [], "not_drawn": 2})
    );
    let mut stale = answer;
    stale["snapshot"]["atoms_sha256"] = json!("1");
    let e = build(&a, &HashMap::new(), &v, &options(), &[stale]).unwrap_err();
    assert!(e.contains("written against"), "{e}");
}

#[test]
fn an_outlier_group_is_no_region_of_its_own() {
    // Twelve groups in three regions of meaning, and one claim far from all.
    let mut vs: Vec<Vec<f32>> = (0..12)
        .flat_map(|g| (0..10).map(move |k| vector(g % 3, g * 10 + k)))
        .collect();
    vs.push((0..8).map(|d| if d == 7 { 1.0 } else { 0.0 }).collect());
    let refs: Vec<&[f32]> = vs.iter().map(Vec::as_slice).collect();
    let group_of: Vec<usize> = (0..121).map(|k| (k / 10).min(12)).collect();
    let r = regions_of(&refs, &group_of, 13, 4);
    assert_eq!(r.iter().max(), Some(&2), "{r:?}");
}

#[test]
fn a_region_names_a_surname_with_its_particle() {
    let names = vec![
        "W. E. B. Du Bois".to_string(),
        "Bas van Fraassen".to_string(),
    ];
    let cols: Vec<[usize; 4]> = (0..12).map(|k| [0, k % 2, 0, 0]).collect();
    let labels = region_labels(&names, &cols, &|_| 0, 1);
    assert_eq!(labels, vec!["Du Bois · van Fraassen".to_string()]);
}

/// `claims-map serve` gives the map's folder and nothing outside it.
#[tokio::test]
async fn the_map_is_served_from_its_folder_and_nothing_outside_it() {
    use axum::http::StatusCode;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("map");
    std::fs::create_dir_all(dir.join("texts")).unwrap();
    std::fs::write(dir.join("index.html"), "<p>map</p>").unwrap();
    std::fs::write(dir.join("texts/0.json"), "[]").unwrap();
    std::fs::write(tmp.path().join("secret.txt"), "no").unwrap();
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(dir.join(".git/config"), "no").unwrap();
    let body = |r: axum::response::Response| async move {
        String::from_utf8(
            axum::body::to_bytes(r.into_body(), usize::MAX)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap()
    };
    let index = super::serve_file(&dir, "/");
    assert_eq!(index.status(), StatusCode::OK);
    assert_eq!(index.headers()["content-type"], "text/html; charset=utf-8");
    assert_eq!(body(index).await, "<p>map</p>");
    let shard = super::serve_file(&dir, "/texts/0.json");
    assert_eq!(shard.headers()["content-type"], "application/json");
    assert_eq!(body(shard).await, "[]");
    for outside in [
        "/../secret.txt",
        "/texts/../../secret.txt",
        "/.git/config",
        "//etc/passwd",
        "/nope.json",
    ] {
        assert_eq!(
            super::serve_file(&dir, outside).status(),
            StatusCode::NOT_FOUND,
            "{outside}"
        );
    }
}
