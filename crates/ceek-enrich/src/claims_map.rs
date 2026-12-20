// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek-enrich claims-map <corpus> --out <dir>`: a corpus's claims as a map
//! of meaning, written as `claims-map.json` (`ceek-claims-map/2`), the claims'
//! texts beside it in `texts/<shard>.json` (one shard a region, fetched when a
//! claim is opened), and the page that draws them (`index.html`, deck.gl).
//! `claims-map.json` holds each claim as columns of numbers (place, colour,
//! subject, group, document), so all of SEP's 168,000 claims are 7 MB and
//! their texts 73 MB beside it. The operator's Addition, 2026-12-18:
//! the demo's map ("this is philosophy") had been drawn by a scratch tool
//! that read `atlas/atoms.json` directly, re-embedded the claims, laid them out
//! from a random start and labelled the topics by hand; a reader could not
//! make it again with the system alone.
//!
//! What the map is made of, and where each part comes from:
//! - the claims are the atlas as `atlas --json` gives it ([`atlas_json::project`]):
//!   each claim with a subject the graph resolved is a point;
//! - a claim's place is its vector in the graph's own search index
//!   (`atoms_ann.lance`, embedded by the corpus's embedder), laid out in two
//!   dimensions by t-SNE started from the vectors' first two principal
//!   components ([`layout`]). Everything else the map holds (which claims,
//!   their groups, names, counts and lines) is the same for the same graph;
//!   the places are not, to the point: bhtsne's neighbour search draws its
//!   vantage points from the system's entropy, with no seed to give it, and
//!   t-SNE carries a small difference into a different picture of the same
//!   regions. A map that must stay put (a film) keeps its `claims-map.json`.
//!   Past [`DIRECT_MAX`] claims the places are by group ([`layout_by_group`]):
//!   t-SNE over the groups' mean vectors, each group's claims about its place
//!   by their own principal components (all of SEP: 1,768 entries, 115 s in a
//!   debug build, 4.9 GB);
//! - a claim's group is a field of its document (`--group`, for SEP the
//!   `entry_title` sep-prep writes, else `entry`); without one, the page of its
//!   document's url (the url without its `#fragment`);
//! - a group's region is a k-means cluster of the groups' mean vectors, one for
//!   about every 75 groups ([`regions`]), named by the subjects most its own
//!   (all of SEP: 21 regions, among them "Aristotle · Socrates · Plato",
//!   "Heidegger · Hegel · Nietzsche", "Zhuangzi · Mencius · Xunzi"); the page
//!   colours the claims by region;
//! - a subject (a person) sits at the centre of its claims;
//! - `--answer <cec-answer.json>` (`ceek-enrich answer`) adds the answer as a
//!   tour the page plays: each sentence in turn, its cited claims lit. An
//!   answer written against another snapshot of the graph is refused;
//! - `--colour <field>` names the claim field the page can colour by (SEP:
//!   `stance`), and `--text <field>` the one it shows as what the subject is
//!   said to hold (SEP: `theory`); the quote is always shown;
//! - `--against <field>=<v>,<v>` draws a line from a claim's subject to each
//!   other subject the claim names as the one opposed: named in the `--text`
//!   field, or possessive in the quote ("Kant's description"). A name merely
//!   beside the subject's ("such figures as Huygens and Leibniz") is an ally
//!   or a source. On 20 held-out SEP entries (2026-12-18) any name in the
//!   quote gave 142 lines, among them allies and co-authors; this rule gave
//!   56, the strongest of them Strawson against Russell, Kant, Austin and
//!   Grice, Leibniz and Huygens against Newton, Xunzi against Mencius. It is a
//!   rule over the graph's text, not a relation the reader stated: the page
//!   says so.
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use serde_json::{Value, json};

use sovereign_enrichment_catalog::paths;

use crate::{atlas_json, gather};

pub const FORMAT: &str = "ceek-claims-map/2";
/// Up to this many claims, each is placed by t-SNE over every claim
/// ([`layout`]); past it, by group ([`layout_by_group`]).
const DIRECT_MAX: usize = 20_000;
/// The share of the map the groups' discs fill together.
const GROUP_FILL: f64 = 0.35;
/// About one region for this many groups; SEP's 1,770 entries make 24.
const GROUPS_PER_REGION: f64 = 75.0;
const MAX_REGIONS: usize = 32;
const KMEANS_ITERATIONS: usize = 25;
/// The fewest claims a subject holds in a region to name it.
const REGION_NAME_MIN: usize = 5;
/// Words a surname keeps before it when a region is named by it.
const SURNAME_PARTICLES: [&str; 10] = [
    "du", "de", "da", "van", "von", "der", "le", "la", "ibn", "al",
];
const PAGE: &str = include_str!("claims_map.html");
const DATA_FILE: &str = "claims-map.json";
/// t-SNE fitting iterations: enough for 20 SEP entries' 1,522 claims to settle
/// into their entries (claims 2-3x nearer their entry's centre than the map's).
const EPOCHS: usize = 1000;
/// Power iterations for each principal component of the starting layout.
const PCA_ITERATIONS: usize = 30;
/// The shortest surname a line is drawn to: shorter ones ("Ross", "Ayer" are
/// four) meet words of the text too often to name a person.
const MIN_SURNAME: usize = 4;

const USAGE: &str = "usage: ceek-enrich claims-map <corpus> [--out <dir>] [--group <document field>] \
[--colour <claim field>] [--text <claim field>] [--against <field>=<value>,<value>...] [--title <text>] \
[--answer <cec-answer.json>]...";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Options {
    pub group: Option<String>,
    pub colour: Option<String>,
    pub text: Option<String>,
    pub against: Option<(String, Vec<String>)>,
    pub title: Option<String>,
    /// Answer records (`ceek-enrich answer`, `cec-answer/1`) the page plays as
    /// tours: each sentence in turn, its cited claims lit on the map.
    pub answers: Vec<PathBuf>,
}

fn parse(args: &[String]) -> Result<(String, PathBuf, Options), String> {
    let corpus = args
        .first()
        .filter(|a| !a.starts_with("--"))
        .ok_or(USAGE)?
        .clone();
    let mut out = None;
    let mut o = Options::default();
    let mut it = args[1..].iter();
    while let Some(flag) = it.next() {
        let mut value = || {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value\n{USAGE}"))
        };
        match flag.as_str() {
            "--out" => out = Some(PathBuf::from(value()?)),
            "--group" => o.group = Some(value()?),
            "--colour" | "--color" => o.colour = Some(value()?),
            "--text" => o.text = Some(value()?),
            "--title" => o.title = Some(value()?),
            "--answer" => o.answers.push(PathBuf::from(value()?)),
            "--against" => {
                let v = value()?;
                let (field, values) = v.split_once('=').ok_or_else(|| {
                    format!("--against takes <field>=<value>,<value>..., not `{v}`")
                })?;
                o.against = Some((
                    field.to_string(),
                    values
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect(),
                ));
            }
            other => return Err(format!("unknown flag `{other}`\n{USAGE}")),
        }
    }
    let out = out.unwrap_or_else(|| default_dir(&corpus));
    Ok((corpus, out, o))
}

/// Where a record's claims map goes when `--out` names no folder: beside
/// its enrichment state, where the door serves it at `/claims/<corpus>/`.
/// Not in the record's index, which `publish` hashes into its layers.
pub fn default_dir(corpus: &str) -> PathBuf {
    paths::enrichment_root(corpus).join("claims-map")
}

/// Where `claims-map serve` listens unless `--listen` says.
const SERVE_DEFAULT: &str = "127.0.0.1:8791";

const SERVE_USAGE: &str = "usage: ceek-enrich claims-map serve <dir> [--listen <addr:port>]";

/// `claims-map serve <dir> [--listen <addr:port>]`: a written map's folder
/// over HTTP on this machine. The page fetches its data and the claims'
/// texts, which a browser refuses to a page opened as a file, so the map
/// needs a server, and this one needs nothing outside ceek.
async fn serve(args: &[String]) -> i32 {
    let mut dir: Option<PathBuf> = None;
    let mut listen = SERVE_DEFAULT.to_string();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--listen" => match it.next() {
                Some(v) => listen = v.clone(),
                None => {
                    eprintln!("--listen needs a value\n{SERVE_USAGE}");
                    return 2;
                }
            },
            other if dir.is_none() && !other.starts_with("--") => dir = Some(PathBuf::from(other)),
            other => {
                eprintln!("unknown argument `{other}`\n{SERVE_USAGE}");
                return 2;
            }
        }
    }
    let Some(dir) = dir else {
        eprintln!("{SERVE_USAGE}");
        return 2;
    };
    if !dir.join("index.html").is_file() || !dir.join("claims-map.json").is_file() {
        eprintln!(
            "error: {} holds no map (index.html and claims-map.json): write one with `claims-map <corpus> --out {}`",
            dir.display(),
            dir.display()
        );
        return 2;
    }
    let listener = match tokio::net::TcpListener::bind(&listen).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("error: listening on {listen}: {e}");
            return 1;
        }
    };
    let app = axum::Router::new().fallback(move |uri: axum::http::Uri| {
        let dir = dir.clone();
        async move { serve_file(&dir, uri.path()) }
    });
    println!("  the map: http://{listen}/  (Ctrl-C stops it)");
    match axum::serve(listener, app).await {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("error: serving: {e}");
            1
        }
    }
}

/// The file `path` names under `dir`, or 404. A path with an empty, hidden
/// or `..` part is never served, so nothing outside the folder is.
pub(crate) fn serve_file(dir: &std::path::Path, path: &str) -> axum::response::Response {
    use axum::http::{StatusCode, header};
    use axum::response::IntoResponse;
    let rel = match path.trim_start_matches('/') {
        "" => "index.html",
        r => r,
    };
    if rel.split('/').any(|p| p.is_empty() || p.starts_with('.')) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let kind = match rel.rsplit_once('.').map(|(_, ext)| ext) {
        Some("html") => "text/html; charset=utf-8",
        Some("json") => "application/json",
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        _ => "application/octet-stream",
    };
    match std::fs::read(dir.join(rel)) {
        Ok(bytes) => ([(header::CONTENT_TYPE, kind)], bytes).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

pub async fn run(args: &[String]) -> i32 {
    if args.first().map(String::as_str) == Some("serve") {
        return serve(&args[1..]).await;
    }
    let (corpus, out, opts) = match parse(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    match write(&corpus, &out, &opts).await {
        Ok(summary) => {
            println!("{summary}");
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

async fn write(corpus: &str, out: &std::path::Path, opts: &Options) -> Result<String, String> {
    let index = paths::indexes_dir().join(corpus);
    let atoms_path = index.join("atlas/atoms.json");
    let bytes = std::fs::read(&atoms_path)
        .map_err(|e| format!("no atlas for `{corpus}` ({}: {e})", atoms_path.display()))?;
    let atlas = atlas_json::project(corpus, &bytes)?;
    let docs = gather::load(&index)?;
    let group_of: HashMap<String, String> = match &opts.group {
        Some(field) => docs
            .iter()
            .filter_map(|d| Some((d.source.clone(), plain(d.fields.get(field)?)?)))
            .collect(),
        None => HashMap::new(),
    };
    if let Some(field) = &opts.group {
        if group_of.is_empty() {
            return Err(format!(
                "no document of `{corpus}` carries the field `{field}`"
            ));
        }
    }
    let table =
        corpus_engine_atlas_reader::ann_store::AnnSeedTable::open_for_atlas(&index.join("atlas"))
            .await
            .map_err(|e| format!("the atlas's search index could not be opened: {e}"))?;
    let vectors: HashMap<String, Vec<f32>> = table
        .all_rows()
        .await
        .map_err(|e| format!("the atlas's search index could not be read: {e}"))?
        .into_iter()
        .collect();
    let answers: Vec<Value> = opts
        .answers
        .iter()
        .map(|p| {
            let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
            serde_json::from_slice(&bytes).map_err(|e| format!("{}: not JSON: {e}", p.display()))
        })
        .collect::<Result<_, String>>()?;
    let Map { data: map, texts } = build(&atlas, &group_of, &vectors, opts, &answers)?;
    let shards = out.join("texts");
    std::fs::create_dir_all(&shards).map_err(|e| format!("{}: {e}", shards.display()))?;
    for (i, rows) in texts.iter().enumerate() {
        let path = shards.join(format!("{i}.json"));
        std::fs::write(&path, rows.to_string()).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    std::fs::write(out.join(DATA_FILE), map.to_string())
        .map_err(|e| format!("{}: {e}", out.display()))?;
    std::fs::write(out.join("index.html"), PAGE).map_err(|e| format!("{}: {e}", out.display()))?;
    // The page's deck.gl beside it, so the map opens with no network.
    std::fs::write(out.join(crate::map::DECK_GL_FILE), crate::map::DECK_GL)
        .map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(format!(
        "{}: {} claims of {} subjects in {} groups and {} regions, {} lines; left out {} with no subject, {} with no vector -> {}",
        corpus,
        map["claims"]["x"].as_array().map_or(0, Vec::len),
        map["people"].as_array().map_or(0, Vec::len),
        map["groups"].as_array().map_or(0, Vec::len),
        map["regions"].as_array().map_or(0, Vec::len),
        map["lines"].as_array().map_or(0, Vec::len),
        map["left_out"]["no_subject"],
        map["left_out"]["no_vector"],
        out.join("index.html").display()
    ))
}

/// A field's value as text: a string, or a list's first string.
fn plain(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        Value::Array(a) => a.iter().find_map(plain),
        _ => None,
    }
}

/// A claim field's established value (`cec-atlas/1` `fields.<name>.value`).
fn field(claim: &Value, name: &str) -> Option<String> {
    plain(&claim["fields"][name]["value"])
}

/// The url a document id names, without its `#fragment`: the page it is part of.
fn page(document: &str) -> String {
    document.split('#').next().unwrap_or(document).to_string()
}

/// The map and its texts, as written: `claims-map.json` and one
/// `texts/<shard>.json` a shard.
#[derive(Debug, Clone, PartialEq)]
pub struct Map {
    pub data: Value,
    /// Each shard's rows, `[claim index, text, quote]`, in claim order; a
    /// claim's shard is its group's region (the one shard when there are no
    /// regions).
    pub texts: Vec<Value>,
}

/// The map, from the atlas (`cec-atlas/1`), each document's group, and each
/// atom's vector, with the answer records to play as tours. Pure, so it is
/// tested without a store.
pub fn build(
    atlas: &Value,
    group_of: &HashMap<String, String>,
    vectors: &HashMap<String, Vec<f32>>,
    o: &Options,
    answers: &[Value],
) -> Result<Map, String> {
    let claims = atlas["claims"]
        .as_array()
        .ok_or("the atlas has no claims")?;
    let (mut no_subject, mut no_vector) = (0usize, 0usize);
    let mut kept: Vec<(&Value, &Vec<f32>)> = Vec::new();
    for c in claims {
        if c["subject"].as_str().is_none() || c["subject_name"].as_str().is_none() {
            no_subject += 1;
            continue;
        }
        match c["id"].as_str().and_then(|id| vectors.get(id)) {
            Some(v) => kept.push((c, v)),
            None => no_vector += 1,
        }
    }
    if kept.is_empty() {
        return Err("no claim has both a subject and a vector in the search index".into());
    }

    let index_of =
        |list: &mut Vec<String>, at: &mut HashMap<String, usize>, key: String| -> usize {
            *at.entry(key.clone()).or_insert_with(|| {
                list.push(key);
                list.len() - 1
            })
        };
    let (mut groups, mut group_at) = (Vec::new(), HashMap::new());
    let (mut colours, mut colour_at) = (Vec::new(), HashMap::new());
    let (mut subjects, mut subject_at) = (Vec::new(), HashMap::new());
    let (mut docs, mut doc_at) = (Vec::new(), HashMap::new());
    let mut names: Vec<String> = Vec::new();
    // Per claim: colour, subject, group, document.
    let mut cols: Vec<[usize; 4]> = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    for (c, _) in &kept {
        let doc = c["document_id"].as_str().unwrap_or("").to_string();
        let g = group_of.get(&doc).cloned().unwrap_or_else(|| page(&doc));
        let g = index_of(&mut groups, &mut group_at, g);
        let colour = o
            .colour
            .as_deref()
            .and_then(|f| field(c, f))
            .unwrap_or_default();
        let colour = index_of(&mut colours, &mut colour_at, colour);
        let subject = c["subject"].as_str().unwrap().to_string();
        let s = index_of(&mut subjects, &mut subject_at, subject);
        if names.len() <= s {
            names.push(c["subject_name"].as_str().unwrap().to_string());
        }
        let d = index_of(&mut docs, &mut doc_at, doc);
        texts.push(
            o.text
                .as_deref()
                .and_then(|f| field(c, f))
                .unwrap_or_default(),
        );
        cols.push([colour, s, g, d]);
    }
    let vecs: Vec<&[f32]> = kept.iter().map(|(_, v)| v.as_slice()).collect();
    let group_of_claim: Vec<usize> = cols.iter().map(|c| c[2]).collect();
    let xy = if kept.len() <= DIRECT_MAX {
        layout(&vecs)
    } else {
        layout_by_group(&vecs, &group_of_claim, groups.len())
    };
    let region_of_group = regions(&vecs, &group_of_claim, groups.len());
    let region_count = region_of_group.iter().max().map_or(0, |m| m + 1);

    // Each subject, group and region at the centre of its claims.
    let centres = |key: &dyn Fn(usize) -> usize, len: usize| -> Vec<(f64, f64, usize)> {
        let mut sums = vec![(0.0, 0.0, 0usize); len];
        for (k, p) in xy.iter().enumerate() {
            let e = &mut sums[key(k)];
            e.0 += p[0];
            e.1 += p[1];
            e.2 += 1;
        }
        sums.into_iter()
            .map(|(x, y, n)| (round(x / n.max(1) as f64), round(y / n.max(1) as f64), n))
            .collect()
    };
    let people: Vec<Value> = names
        .iter()
        .zip(centres(&|k| cols[k][1], subjects.len()))
        .map(|(n, (x, y, k))| json!({"name": n, "x": x, "y": y, "n": k}))
        .collect();
    let group_list: Vec<Value> = groups
        .iter()
        .zip(centres(&|k| cols[k][2], groups.len()))
        .enumerate()
        .map(|(g, (name, (x, y, n)))| {
            json!({"name": group_label(name), "x": x, "y": y, "n": n,
                   "region": region_of_group.get(g).copied().unwrap_or(0)})
        })
        .collect();
    let region_of = |k: usize| region_of_group.get(cols[k][2]).copied().unwrap_or(0);
    let region_list: Vec<Value> = if region_count == 0 {
        Vec::new()
    } else {
        let labels = region_labels(&names, &cols, &region_of, region_count);
        labels
            .into_iter()
            .zip(centres(&region_of, region_count))
            .map(|(name, (x, y, n))| json!({"name": name, "x": x, "y": y, "n": n}))
            .collect()
    };
    let mut shards: Vec<Vec<Value>> = vec![Vec::new(); region_count.max(1)];
    for (k, (c, _)) in kept.iter().enumerate() {
        shards[region_of(k)].push(json!([k, texts[k], c["quote"]]));
    }

    let lines = match &o.against {
        Some((f, values)) => against(&kept, &texts, &names, &subject_at, f, values),
        None => BTreeMap::new(),
    };
    let column = |f: &dyn Fn(usize) -> Value| -> Vec<Value> { (0..kept.len()).map(f).collect() };
    let data = json!({
        "format": FORMAT,
        "corpus": atlas["corpus"],
        "atoms_sha256": atlas["atoms_sha256"],
        "title": o.title.clone().unwrap_or_else(|| atlas["corpus"].as_str().unwrap_or("").to_string()),
        "group_field": o.group,
        "colour_field": o.colour,
        "text_field": o.text,
        "against": o.against.as_ref().map(|(f, v)| json!({"field": f, "values": v})),
        "regions": region_list,
        "groups": group_list,
        "colours": colours,
        "people": people,
        "documents": docs,
        "claims": {
            "x": column(&|k| json!((xy[k][0] * 10.0).round() as i64)),
            "y": column(&|k| json!((xy[k][1] * 10.0).round() as i64)),
            "colour": column(&|k| json!(cols[k][0])),
            "subject": column(&|k| json!(cols[k][1])),
            "group": column(&|k| json!(cols[k][2])),
            "document": column(&|k| json!(cols[k][3])),
        },
        "texts": shards.len(),
        "lines": lines.iter().map(|((a, b), ks)| json!([a, b, ks])).collect::<Vec<_>>(),
        "left_out": {"no_subject": no_subject, "no_vector": no_vector},
        "tours": tours(atlas, &kept, answers)?,
    });
    Ok(Map {
        data,
        texts: shards.into_iter().map(Value::Array).collect(),
    })
}

/// Each answer record as a tour: its question, and each sentence with the
/// map's indices of the claims it cites. A citation token's last field is the
/// claim; one the map does not draw (no subject, no vector, or an archived
/// claim) is counted as `not_drawn`. An answer written against another
/// corpus or another snapshot of the records is refused, naming both.
fn tours(
    atlas: &Value,
    kept: &[(&Value, &Vec<f32>)],
    answers: &[Value],
) -> Result<Vec<Value>, String> {
    let index: HashMap<&str, usize> = kept
        .iter()
        .enumerate()
        .filter_map(|(k, (c, _))| Some((c["id"].as_str()?, k)))
        .collect();
    answers
        .iter()
        .map(|a| {
            if a["format"] != "cec-answer/1" {
                return Err(format!("an answer is {}, not cec-answer/1", a["format"]));
            }
            let (corpus, snapshot) = (&a["corpus"], &a["snapshot"]["atoms_sha256"]);
            if *corpus != atlas["corpus"] || *snapshot != atlas["atoms_sha256"] {
                return Err(format!(
                    "the answer to {} was written against {corpus} at {snapshot}, not {} at {}",
                    a["question"], atlas["corpus"], atlas["atoms_sha256"]
                ));
            }
            let sentences: Vec<Value> = a["sentences"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| {
                    let (mut claims, mut not_drawn) = (Vec::new(), 0usize);
                    for c in s["citations"].as_array().into_iter().flatten() {
                        let token = c["token"].as_str().unwrap_or("");
                        let claim = token.rsplit(':').next().unwrap_or("");
                        match (token.split(':').nth(2), index.get(claim)) {
                            (Some("atlas"), Some(&k)) if !claims.contains(&k) => claims.push(k),
                            (Some("atlas"), Some(_)) => {}
                            _ => not_drawn += 1,
                        }
                    }
                    json!({"text": s["text"], "claims": claims, "not_drawn": not_drawn})
                })
                .collect();
            Ok(json!({"question": a["question"], "sentences": sentences}))
        })
        .collect()
}

/// Each group's mean vector, unit length.
fn centroids(vectors: &[&[f32]], group_of: &[usize], groups: usize) -> (Vec<Vec<f32>>, Vec<usize>) {
    let d = vectors[0].len();
    let mut sums = vec![vec![0f32; d]; groups];
    let mut counts = vec![0usize; groups];
    for (v, &g) in vectors.iter().zip(group_of) {
        let s = &mut sums[g];
        for i in 0..d {
            s[i] += v[i];
        }
        counts[g] += 1;
    }
    for s in &mut sums {
        let norm = s.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12);
        s.iter_mut().for_each(|x| *x /= norm);
    }
    (sums, counts)
}

/// Places for many claims, in two steps: each group at its place in a
/// [`layout`] of the groups' mean vectors, then each claim about its group's
/// place by the group's own first two principal components, within a disc
/// whose area is the group's share of the map. t-SNE over every claim would
/// search neighbours among 181,000 vectors of 1,024 dimensions; over SEP's
/// 1,770 entries it takes seconds. Claims of one group stay together, and
/// groups near in meaning lie near.
pub fn layout_by_group(vectors: &[&[f32]], group_of: &[usize], groups: usize) -> Vec<[f64; 2]> {
    let (cents, counts) = centroids(vectors, group_of, groups);
    let at = layout(&cents.iter().map(Vec::as_slice).collect::<Vec<_>>());
    let total = vectors.len() as f64;
    // Discs together fill about GROUP_FILL of a 2,000-unit square.
    let unit = (GROUP_FILL * 2000.0 * 2000.0 / (std::f64::consts::PI * total)).sqrt();
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); groups];
    for (k, &g) in group_of.iter().enumerate() {
        members[g].push(k);
    }
    // Each group's claims about its place, the groups spread over threads.
    let place = |g: usize| -> Vec<(usize, [f64; 2])> {
        let ks = &members[g];
        if ks.is_empty() {
            return Vec::new();
        }
        let radius = unit * (counts[g] as f64).sqrt();
        let local = pca2(&ks.iter().map(|&k| vectors[k]).collect::<Vec<_>>());
        let mut r: Vec<f64> = local
            .iter()
            .map(|p| (p[0] * p[0] + p[1] * p[1]).sqrt())
            .collect();
        r.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let reach = r[((r.len() - 1) as f64 * 0.98) as usize].max(1e-12);
        ks.iter()
            .zip(&local)
            .map(|(&k, p)| {
                (
                    k,
                    [
                        round(at[g][0] + p[0] / reach * radius),
                        round(at[g][1] + p[1] / reach * radius),
                    ],
                )
            })
            .collect()
    };
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(16);
    let placed: Vec<Vec<(usize, [f64; 2])>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|t| {
                let place = &place;
                scope.spawn(move || {
                    (t..groups)
                        .step_by(threads)
                        .flat_map(place)
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("a placing thread panicked"))
            .collect()
    });
    let mut out = vec![[0.0f64; 2]; vectors.len()];
    for (k, p) in placed.into_iter().flatten() {
        out[k] = p;
    }
    out
}

/// Each group's region: k-means over the groups' mean vectors, weighted by
/// their claims, about one region for every [`GROUPS_PER_REGION`] groups (at
/// most [`MAX_REGIONS`]); no regions (an empty list) for fewer than four. The
/// first centre is the largest group, each next the group farthest from every
/// centre so far, so the regions are the same for the same graph.
pub fn regions(vectors: &[&[f32]], group_of: &[usize], groups: usize) -> Vec<usize> {
    let k = ((groups as f64 / GROUPS_PER_REGION).round() as usize).min(MAX_REGIONS);
    if k < 4 {
        return Vec::new();
    }
    regions_of(vectors, group_of, groups, k)
}

/// [`regions`] with `k` given.
pub fn regions_of(vectors: &[&[f32]], group_of: &[usize], groups: usize, k: usize) -> Vec<usize> {
    let (cents, counts) = centroids(vectors, group_of, groups);
    let dot = |a: &[f32], b: &[f32]| {
        let mut s = 0f32;
        for i in 0..a.len() {
            s += a[i] * b[i];
        }
        s
    };
    let first = (0..groups)
        .max_by_key(|&g| (counts[g], std::cmp::Reverse(g)))
        .unwrap();
    let mut centres: Vec<Vec<f32>> = vec![cents[first].clone()];
    // Each group's likeness to its nearest centre so far.
    let mut nearest: Vec<f32> = (0..groups).map(|g| dot(&cents[g], &centres[0])).collect();
    while centres.len() < k {
        let far = (0..groups)
            .filter(|&g| counts[g] > 0)
            .min_by(|&a, &b| nearest[a].partial_cmp(&nearest[b]).unwrap().then(a.cmp(&b)))
            .unwrap();
        centres.push(cents[far].clone());
        let c = centres.last().unwrap();
        for g in 0..groups {
            nearest[g] = nearest[g].max(dot(&cents[g], c));
        }
    }
    let mut region = vec![0usize; groups];
    for _ in 0..KMEANS_ITERATIONS {
        for g in 0..groups {
            let mut best = (f32::MIN, 0);
            for (r, c) in centres.iter().enumerate() {
                let s = dot(&cents[g], c);
                if s > best.0 {
                    best = (s, r);
                }
            }
            region[g] = best.1;
        }
        let d = cents[0].len();
        let mut sums = vec![vec![0f32; d]; k];
        for g in 0..groups {
            for (s, x) in sums[region[g]].iter_mut().zip(&cents[g]) {
                *s += x * counts[g] as f32;
            }
        }
        for (c, s) in centres.iter_mut().zip(sums) {
            let norm = s.iter().map(|x| x * x).sum::<f32>().sqrt();
            if norm > 1e-12 {
                *c = s.into_iter().map(|x| x / norm).collect();
            }
        }
    }
    // A region holding under an eighth of its fair share of the claims is an
    // outlier the farthest-first start picked (on all of SEP, one entry of 2
    // claims): its groups go to their nearest other region.
    let total: usize = counts.iter().sum();
    let mut weight = vec![0usize; k];
    for g in 0..groups {
        weight[region[g]] += counts[g];
    }
    let small: Vec<bool> = weight.iter().map(|&w| w * k * 8 < total).collect();
    if small.iter().any(|&s| s) && small.iter().any(|&s| !s) {
        for g in 0..groups {
            if small[region[g]] {
                let mut best = (f32::MIN, region[g]);
                for (r, c) in centres.iter().enumerate().filter(|(r, _)| !small[*r]) {
                    let s = dot(&cents[g], c);
                    if s > best.0 {
                        best = (s, r);
                    }
                }
                region[g] = best.1;
            }
        }
    }
    // Number the regions by their first group, so the numbering is the
    // groups' order.
    let mut renumber: HashMap<usize, usize> = HashMap::new();
    for r in &region {
        let next = renumber.len();
        renumber.entry(*r).or_insert(next);
    }
    region.iter().map(|r| renumber[r]).collect()
}

/// Each region's name: the subjects most its own, by the share of their
/// claims it holds times how many it holds, each subject named in the one
/// region holding most of its claims, at most three, by the last word of
/// their names ("Kant · Fichte · Hegel"). A region whose subjects are all
/// another's is named by its largest group's subjects anyway.
fn region_labels(
    names: &[String],
    cols: &[[usize; 4]],
    region_of: &dyn Fn(usize) -> usize,
    regions: usize,
) -> Vec<String> {
    let mut held: Vec<HashMap<usize, usize>> = vec![HashMap::new(); regions];
    let mut total: HashMap<usize, usize> = HashMap::new();
    for (k, c) in cols.iter().enumerate() {
        *held[region_of(k)].entry(c[1]).or_default() += 1;
        *total.entry(c[1]).or_default() += 1;
    }
    let home: HashMap<usize, usize> = total
        .keys()
        .map(|&s| {
            let r = (0..regions)
                .max_by_key(|&r| (held[r].get(&s).copied().unwrap_or(0), std::cmp::Reverse(r)))
                .unwrap();
            (s, r)
        })
        .collect();
    let short = |s: usize| -> String {
        let n = names[s].trim_end_matches("’s").trim_end_matches("'s");
        let w: Vec<&str> = n.split_whitespace().collect();
        // A surname's particle stays with it: "Du Bois", "van Fraassen".
        match w.as_slice() {
            [.., p, last] if SURNAME_PARTICLES.contains(&p.to_lowercase().as_str()) => {
                format!("{p} {last}")
            }
            [.., last] => last.to_string(),
            [] => n.to_string(),
        }
    };
    (0..regions)
        .map(|r| {
            let mut ranked: Vec<(f64, usize)> = held[r]
                .iter()
                .filter(|(_, m)| **m >= REGION_NAME_MIN)
                .map(|(&s, &m)| (m as f64 * m as f64 / total[&s] as f64, s))
                .collect();
            ranked.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap().then(a.1.cmp(&b.1)));
            let own: Vec<usize> = ranked
                .iter()
                .filter(|(_, s)| home[s] == r)
                .map(|(_, s)| *s)
                .collect();
            let pick = if own.is_empty() {
                ranked.iter().map(|(_, s)| *s).collect()
            } else {
                own
            };
            let mut words: Vec<String> = Vec::new();
            for s in pick {
                let w = short(s);
                if !words.contains(&w) {
                    words.push(w);
                }
                if words.len() == 3 {
                    break;
                }
            }
            words.join(" · ")
        })
        .collect()
}

fn round(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// A group's label: a url's last path segment, a slug's dashes as spaces.
fn group_label(g: &str) -> String {
    let last = g.trim_end_matches('/').rsplit('/').next().unwrap_or(g);
    let label = if g.contains("://") { last } else { g };
    if label.contains(' ') {
        label.to_string()
    } else {
        label.replace('-', " ")
    }
}

/// Lines from a claim's subject to each other subject it names as opposed
/// (see the module comment): by a surname of at least [`MIN_SURNAME`] letters,
/// capitalised, that one subject alone bears.
fn against(
    kept: &[(&Value, &Vec<f32>)],
    texts: &[String],
    names: &[String],
    subject_at: &HashMap<String, usize>,
    f: &str,
    values: &[String],
) -> BTreeMap<(usize, usize), Vec<usize>> {
    let mut bearers: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, n) in names.iter().enumerate() {
        let Some(w) = n
            .split(|c: char| !c.is_alphanumeric() && c != '-')
            .filter(|w| !w.is_empty())
            .last()
        else {
            continue;
        };
        if w.chars().count() >= MIN_SURNAME && w.chars().next().is_some_and(char::is_uppercase) {
            let b = bearers.entry(w.to_string()).or_default();
            if !b.contains(&i) {
                b.push(i);
            }
        }
    }
    let mut lines: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
    for (k, (c, _)) in kept.iter().enumerate() {
        if !field(c, f).is_some_and(|v| values.contains(&v)) {
            continue;
        }
        let holder = subject_at[c["subject"].as_str().unwrap()];
        let quote = c["quote"].as_str().unwrap_or("");
        let possessive = quote
            .split(|ch: char| !ch.is_alphanumeric() && ch != '-' && ch != '’' && ch != '\'')
            .filter_map(|w| w.strip_suffix("’s").or_else(|| w.strip_suffix("'s")));
        let named = texts[k]
            .split(|ch: char| !ch.is_alphanumeric() && ch != '-')
            .chain(possessive);
        for w in named {
            if let Some([target]) = bearers.get(w).map(Vec::as_slice) {
                if *target != holder {
                    let v = lines.entry((holder, *target)).or_default();
                    if !v.contains(&k) {
                        v.push(k);
                    }
                }
            }
        }
    }
    lines
}

/// Two-dimensional places for the vectors: their first two principal
/// components as the start, then t-SNE (Barnes-Hut) from there, scaled so the
/// middle 96% of points spans about 2,000 units. The start is deterministic;
/// the fit is not (see the module comment).
pub fn layout(vectors: &[&[f32]]) -> Vec<[f64; 2]> {
    let n = vectors.len();
    let start = pca2(vectors);
    let placed: Vec<[f64; 2]> = if n < 8 {
        start
    } else {
        let perplexity = ((n as f32) / 60.0)
            .clamp(5.0, 50.0)
            .min(((n - 1) / 3) as f32);
        // t-SNE starts small: the principal components scaled to a spread of about 1e-4.
        let spread = start
            .iter()
            .map(|p| p[0].abs().max(p[1].abs()))
            .fold(0.0f64, f64::max)
            .max(1e-12);
        let init: Vec<f32> = start
            .iter()
            .flat_map(|p| [(p[0] / spread * 1e-4) as f32, (p[1] / spread * 1e-4) as f32])
            .collect();
        let mut tsne = bhtsne::tSNE::new(vectors);
        tsne.embedding_dim(2)
            .perplexity(perplexity)
            .epochs(EPOCHS)
            .initial_embedding(init)
            .barnes_hut(0.5, |a, b| {
                a.iter()
                    .zip(b.iter())
                    .map(|(x, y)| (x - y).powi(2))
                    .sum::<f32>()
                    .sqrt()
            });
        tsne.embedding()
            .chunks(2)
            .map(|p| [p[0] as f64, p[1] as f64])
            .collect()
    };
    let pct = |k: usize, q: f64| {
        let mut v: Vec<f64> = placed.iter().map(|p| p[k]).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        (
            v[((v.len() - 1) as f64 * q) as usize],
            v[((v.len() - 1) as f64 * (1.0 - q)) as usize],
        )
    };
    let ((x0, x1), (y0, y1)) = (pct(0, 0.02), pct(1, 0.02));
    let span = (x1 - x0).max(y1 - y0).max(1e-12);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    placed
        .iter()
        .map(|p| {
            [
                round((p[0] - cx) / span * 2000.0),
                round((p[1] - cy) / span * 2000.0),
            ]
        })
        .collect()
}

/// Each vector's coordinates on the first two principal components, by power
/// iteration from fixed starts (so the result is deterministic).
fn pca2(vectors: &[&[f32]]) -> Vec<[f64; 2]> {
    // Plain index loops over one contiguous block: the build is a debug
    // build, where iterator chains over 181,000 x 1,024 values took minutes.
    let n = vectors.len();
    let d = vectors[0].len();
    let mut mean = vec![0f64; d];
    for v in vectors {
        for i in 0..d {
            mean[i] += v[i] as f64;
        }
    }
    for m in &mut mean {
        *m /= n as f64;
    }
    let mut x = vec![0f64; n * d];
    for (r, v) in vectors.iter().enumerate() {
        let row = &mut x[r * d..(r + 1) * d];
        for i in 0..d {
            row[i] = v[i] as f64 - mean[i];
        }
    }
    let project = |w: &[f64], r: usize| -> f64 {
        let row = &x[r * d..(r + 1) * d];
        let mut s = 0.0;
        for i in 0..d {
            s += row[i] * w[i];
        }
        s
    };
    let mut components: Vec<Vec<f64>> = Vec::new();
    for c in 0..2 {
        let mut w: Vec<f64> = (0..d)
            .map(|i| if c == 1 && i % 2 == 1 { -1.0 } else { 1.0 })
            .collect();
        for _ in 0..PCA_ITERATIONS {
            let mut s = vec![0f64; d];
            for r in 0..n {
                let a = project(&w, r);
                let row = &x[r * d..(r + 1) * d];
                for i in 0..d {
                    s[i] += a * row[i];
                }
            }
            for p in &components {
                let mut a = 0.0;
                for i in 0..d {
                    a += s[i] * p[i];
                }
                for i in 0..d {
                    s[i] -= a * p[i];
                }
            }
            let mut norm = 0.0;
            for v in &s {
                norm += v * v;
            }
            let norm = norm.sqrt();
            if norm < 1e-12 {
                break;
            }
            for v in &mut s {
                *v /= norm;
            }
            w = s;
        }
        components.push(w);
    }
    (0..n)
        .map(|r| [project(&components[0], r), project(&components[1], r)])
        .collect()
}

#[cfg(test)]
#[path = "claims_map_tests.rs"]
mod tests;
