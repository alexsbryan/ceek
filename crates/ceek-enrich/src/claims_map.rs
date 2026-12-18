// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek-enrich claims-map <corpus> --out <dir>`: a corpus's claims as a map
//! of meaning, written as `claims-map.json` (`ceek-claims-map/1`) and the page
//! that draws it (`index.html`, deck.gl). The operator's Addition, 2026-12-18:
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
//!   regions. A map that must stay put (a film) keeps its `claims-map.json`;
//! - a claim's group is a field of its document (`--group`, for SEP the
//!   `entry_title` sep-prep writes, else `entry`); without one, the page of its
//!   document's url (the url without its `#fragment`);
//! - a subject (a person) sits at the centre of its claims;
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

pub const FORMAT: &str = "ceek-claims-map/1";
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

const USAGE: &str = "usage: ceek-enrich claims-map <corpus> --out <dir> [--group <document field>] \
[--colour <claim field>] [--text <claim field>] [--against <field>=<value>,<value>...] [--title <text>]";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Options {
    pub group: Option<String>,
    pub colour: Option<String>,
    pub text: Option<String>,
    pub against: Option<(String, Vec<String>)>,
    pub title: Option<String>,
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
    Ok((corpus, out.ok_or(USAGE)?, o))
}

pub async fn run(args: &[String]) -> i32 {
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
    let map = build(&atlas, &group_of, &vectors, opts)?;
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    std::fs::write(out.join(DATA_FILE), map.to_string())
        .map_err(|e| format!("{}: {e}", out.display()))?;
    std::fs::write(out.join("index.html"), PAGE).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(format!(
        "{}: {} claims of {} subjects in {} groups, {} lines; left out {} with no subject, {} with no vector -> {}",
        corpus,
        map["claims"].as_array().map_or(0, Vec::len),
        map["people"]
            .as_array()
            .map_or(0, |p| p.iter().filter(|x| !x.is_null()).count()),
        map["groups"].as_array().map_or(0, Vec::len),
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

/// The map, from the atlas (`cec-atlas/1`), each document's group, and each
/// atom's vector. Pure, so it is tested without a store.
pub fn build(
    atlas: &Value,
    group_of: &HashMap<String, String>,
    vectors: &HashMap<String, Vec<f32>>,
    o: &Options,
) -> Result<Value, String> {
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
    let xy = layout(&kept.iter().map(|(_, v)| v.as_slice()).collect::<Vec<_>>());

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
    let mut names: Vec<String> = Vec::new();
    let mut rows: Vec<Value> = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    for ((c, _), p) in kept.iter().zip(&xy) {
        let doc = c["document_id"].as_str().unwrap_or("");
        let g = group_of.get(doc).cloned().unwrap_or_else(|| page(doc));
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
        let text = o
            .text
            .as_deref()
            .and_then(|f| field(c, f))
            .unwrap_or_default();
        texts.push(text.clone());
        rows.push(json!([p[0], p[1], colour, s, g, text, c["quote"], doc]));
    }

    // Each subject at the centre of its claims.
    let mut sums: Vec<(f64, f64, usize)> = vec![(0.0, 0.0, 0); subjects.len()];
    for r in &rows {
        let s = r[3].as_u64().unwrap() as usize;
        sums[s].0 += r[0].as_f64().unwrap();
        sums[s].1 += r[1].as_f64().unwrap();
        sums[s].2 += 1;
    }
    let people: Vec<Value> = names
        .iter()
        .zip(&sums)
        .map(|(n, (x, y, k))| json!({"name": n, "x": round(x / *k as f64), "y": round(y / *k as f64), "n": k}))
        .collect();

    let lines = match &o.against {
        Some((f, values)) => against(&kept, &texts, &names, &subject_at, f, values),
        None => BTreeMap::new(),
    };
    Ok(json!({
        "format": FORMAT,
        "corpus": atlas["corpus"],
        "atoms_sha256": atlas["atoms_sha256"],
        "title": o.title.clone().unwrap_or_else(|| atlas["corpus"].as_str().unwrap_or("").to_string()),
        "group_field": o.group,
        "colour_field": o.colour,
        "text_field": o.text,
        "against": o.against.as_ref().map(|(f, v)| json!({"field": f, "values": v})),
        "groups": groups.iter().map(|g| group_label(g)).collect::<Vec<_>>(),
        "colours": colours,
        "people": people,
        "claims": rows,
        "lines": lines.iter().map(|((a, b), ks)| json!([a, b, ks])).collect::<Vec<_>>(),
        "left_out": {"no_subject": no_subject, "no_vector": no_vector},
    }))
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
    let n = vectors.len();
    let d = vectors[0].len();
    let mut mean = vec![0f64; d];
    for v in vectors {
        for (m, x) in mean.iter_mut().zip(v.iter()) {
            *m += *x as f64 / n as f64;
        }
    }
    let mut components: Vec<Vec<f64>> = Vec::new();
    for c in 0..2 {
        let mut w: Vec<f64> = (0..d)
            .map(|i| if c == 1 && i % 2 == 1 { -1.0 } else { 1.0 })
            .collect();
        for _ in 0..PCA_ITERATIONS {
            let mut s = vec![0f64; d];
            for v in vectors {
                let r: f64 = v
                    .iter()
                    .zip(&mean)
                    .zip(&w)
                    .map(|((x, m), w)| (*x as f64 - m) * w)
                    .sum();
                for ((si, x), m) in s.iter_mut().zip(v.iter()).zip(&mean) {
                    *si += r * (*x as f64 - m);
                }
            }
            for p in &components {
                let a: f64 = s.iter().zip(p).map(|(x, y)| x * y).sum();
                for (si, pi) in s.iter_mut().zip(p) {
                    *si -= a * pi;
                }
            }
            let norm = s.iter().map(|x| x * x).sum::<f64>().sqrt();
            if norm < 1e-12 {
                break;
            }
            w = s.into_iter().map(|x| x / norm).collect();
        }
        components.push(w);
    }
    vectors
        .iter()
        .map(|v| {
            let at = |w: &Vec<f64>| {
                v.iter()
                    .zip(&mean)
                    .zip(w)
                    .map(|((x, m), w)| (*x as f64 - m) * w)
                    .sum::<f64>()
            };
            [at(&components[0]), at(&components[1])]
        })
        .collect()
}

#[cfg(test)]
#[path = "claims_map_tests.rs"]
mod tests;
