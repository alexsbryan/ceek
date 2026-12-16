// SPDX-License-Identifier: AGPL-3.0-or-later
//! A query name no record carries, read by meaning (`ceek-enrich mcp
//! --embed-model --embed-base-url`): the name and every name of the records of
//! its type are embedded, and the one record nearest the name is read for it
//! when it is near (`MIN_COSINE`) and clearly nearer than the next record
//! (`MIN_MARGIN`). The answer always says so: a note with both cosines and the
//! model, `read_by_meaning` in the result, and the query in words naming the
//! name the question used, so a looser match is never taken for an exact one
//! (AGENTS rule 8).
//!
//! Why: "What positions does Thoreau take on paying taxes?" named the idea
//! 'paying taxes', the record calls it 'taxation', and no rule of words or
//! spelling joins them (civil-disobedience-doc, 2026-12-07). Measured on that
//! store with qwen3-embedding-0.6b: 'paying taxes' to 'taxation' 0.889, the next
//! idea ('money') 0.718; 'the government' to 'the American government' 0.873
//! and to 'American government' 0.814, too close to choose, so nothing is read;
//! 'religion' to 'conscience' 0.739, under the floor. A narrower name can read
//! as a broader record ('slavery in Mexico' to 'slavery', 0.854): that is why
//! the reading is shown and never silent.

use serde_json::{Value, json};

/// The least cosine a record's nearest name needs to be read for the query name.
pub const MIN_COSINE: f32 = 0.85;
/// How much nearer than every other record the chosen one must be.
pub const MIN_MARGIN: f32 = 0.1;

/// The one record read for a name, and how near it and the runner-up were.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub record: String,
    pub cosine: f32,
    pub next: Option<(String, f32)>,
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let na: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let nb: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na * nb)
    }
}

/// The record read for the name embedded as `asked`, given each record's
/// name embeddings (a record is as near as its nearest name); `None` when no
/// record is near enough or two are too close to choose.
pub fn pick(asked: &[f32], records: &[(String, Vec<Vec<f32>>)]) -> Option<Reading> {
    let mut scored: Vec<(String, f32)> = records
        .iter()
        .map(|(r, vs)| {
            let best = vs.iter().map(|v| cosine(asked, v)).fold(f32::MIN, f32::max);
            (r.clone(), best)
        })
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (record, best) = scored.first()?.clone();
    let next = scored.get(1).cloned();
    if best < MIN_COSINE || next.as_ref().is_some_and(|(_, c)| best - c < MIN_MARGIN) {
        return None;
    }
    Some(Reading {
        record,
        cosine: best,
        next,
    })
}

/// The embedder the door reads names with.
pub struct Embedder {
    pub client: sovereign_enrichment_build::inference_client::DaemonInferenceClient,
    pub model: String,
}

impl Embedder {
    pub fn new(model: &str, base: &str) -> Result<Self, String> {
        let client = sovereign_enrichment_build::inference_client::DaemonInferenceClient::new(
            base, "unused", model,
        )
        .map_err(|e| format!("the embedding client: {e}"))?
        .with_embed_base_url(base.trim_end_matches('/').trim_end_matches("/v1"));
        Ok(Self {
            client,
            model: model.to_string(),
        })
    }

    /// Read by meaning each name of `query` no record carries; the query with
    /// those names replaced and what was read, one entry per name, for the
    /// answer. A name nothing is read for stays as it was, and is listed
    /// with why. Errors of the embedding service are listed, never hidden.
    pub async fn read(
        &self,
        corpus: &str,
        query: &Value,
        matching: understanding_atlas::atlas_traversal::typed::NameMatch,
    ) -> (Value, Vec<Value>) {
        let Ok(mut q) = serde_json::from_value::<
            understanding_atlas::atlas_traversal::typed::TypedQuery,
        >(query.clone()) else {
            return (query.clone(), Vec::new());
        };
        let corpus_owned = corpus.to_string();
        let q0 = q.clone();
        let unmatched = tokio::task::spawn_blocking(move || {
            crate::ontology_query::unmatched_names(&corpus_owned, &q0, matching)
        })
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
        let mut read = Vec::new();
        for (t, name, records) in unmatched {
            let mut texts = vec![name.clone()];
            for (_, names) in &records {
                texts.extend(names.iter().cloned());
            }
            let vectors = match self.client.embed_batch(&texts).await {
                Ok(v) if v.len() == texts.len() => v,
                Ok(_) => {
                    read.push(json!({ "name": name, "type": t, "read_as": null, "why": "the embedding service answered a different number of vectors" }));
                    continue;
                }
                Err(e) => {
                    read.push(json!({ "name": name, "type": t, "read_as": null, "why": format!("the embedding service failed: {e}") }));
                    continue;
                }
            };
            let mut it = vectors.into_iter();
            let asked = it.next().unwrap_or_default();
            let embedded: Vec<(String, Vec<Vec<f32>>)> = records
                .iter()
                .map(|(r, names)| (r.clone(), it.by_ref().take(names.len()).collect()))
                .collect();
            match pick(&asked, &embedded) {
                Some(r) => {
                    if let Some(next) =
                        crate::ontology_query::renamed(&q, &t, &name, &r.record)
                    {
                        q = next;
                    }
                    read.push(json!({
                        "name": name,
                        "type": t,
                        "read_as": r.record,
                        "cosine": (r.cosine * 1000.0).round() / 1000.0,
                        "next": r.next.as_ref().map(|(n, c)| json!({ "record": n, "cosine": (c * 1000.0).round() / 1000.0 })),
                        "model": self.model,
                    }));
                }
                None => read.push(json!({
                    "name": name,
                    "type": t,
                    "read_as": null,
                    "why": format!("no {t} record is near enough in meaning (cosine {MIN_COSINE}) and nearer than the next by {MIN_MARGIN}"),
                    "model": self.model,
                })),
            }
        }
        let v = serde_json::to_value(&q).unwrap_or_else(|_| query.clone());
        (v, read)
    }
}

/// The cosine band around the listed value a filter picks within which a
/// sibling value reads as near as it ([`means`]).
pub const VALUE_MARGIN: f32 = 0.03;

/// A filter that picks one value of a listed attribute (`text, one of
/// [...]`) and cites words of the question that do not hold the value: the
/// words are read by meaning against the value and its siblings.
#[derive(Debug, Clone, PartialEq)]
pub struct ValueAsk {
    /// The type the filter is on.
    pub on: String,
    pub filter: understanding_atlas::atlas_traversal::typed::AttrFilter,
    /// The filter as `asked_as` says it ("with stance 'advocates'").
    pub in_words: String,
    /// The question's words the filter cites.
    pub words: String,
    /// The attribute's listed values, and which one the filter picks.
    pub values: Vec<String>,
    pub chosen: usize,
    /// The sentence each reading is embedded in, `{}` for the words or value:
    /// the statement's own declared parties ("a person who {} an idea"), so
    /// "take" and "advocates" are read as what a person does with an idea.
    pub frame: String,
    /// The statement's own act, by its declared force ("says" for an
    /// assertive type), read beside the values: words that mean the act more
    /// than the value ask for the statements, not one value of them.
    pub act: Option<&'static str>,
}

/// A type's name with its article ("a person", "an idea").
fn article(t: &str) -> String {
    let an = t.starts_with(|c: char| "aeiouAEIOU".contains(c));
    format!("{} {t}", if an { "an" } else { "a" })
}

/// Whole lowercase words, a space either side (`typed.rs`'s fold).
fn fold(text: &str) -> String {
    let words: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    format!(" {} ", words.join(" "))
}

/// Each filter of `q` that picks a listed value with cited words that do not
/// hold the value's own words. A filter with no cited words is
/// `TypedQuery::unasked_value`'s; a negated one `unasked_negation`'s.
pub fn value_asks(
    q: &understanding_atlas::atlas_traversal::typed::TypedQuery,
    policies: &corpus_engine::enrichment::ontology::OntologyPolicies,
) -> Vec<ValueAsk> {
    use corpus_engine::enrichment::ontology::{AttrFamily, TypeIndex};
    use understanding_atlas::atlas_traversal::typed::{FilterOp, Scalar};
    let index = TypeIndex::from_policies(policies);
    let mut out = Vec::new();
    for (on, f, in_words) in q.filters_on() {
        let value: String = match (f.op, f.negate, &f.value) {
            (FilterOp::Eq, false, Scalar::Text(v)) => v.clone(),
            _ => continue,
        };
        let Some(words) = f
            .asked_by
            .as_deref()
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .map(str::to_string)
        else {
            continue;
        };
        let attrs = index.effective_attributes(&on);
        let Some(values) = attrs.iter().find_map(|a| match &a.family {
            AttrFamily::Text { values } if a.name == f.attribute && !values.is_empty() => {
                Some(values.clone())
            }
            _ => None,
        }) else {
            continue;
        };
        let Some(chosen) = values.iter().position(|v| fold(v) == fold(&value)) else {
            continue;
        };
        if fold(&words).contains(&fold(&value)) {
            continue;
        }
        let object = attrs.iter().find_map(|a| match &a.family {
            AttrFamily::Ref { of } if a.name != f.attribute => Some(of.clone()),
            _ => None,
        });
        let decl = index.get(&on);
        let subject = decl.and_then(|d| d.subject.clone());
        // With a declared voice the speaker does the verb and the subject is
        // what it is done to: "a member who {} an issue", not "an issue who
        // {}" (congress-trades-119, whose remarks are about the issue).
        let voice = index.voice_type().filter(|_| {
            decl.is_some_and(|d| d.kind == understanding_vocab::ontology::decl::TypeKind::Claim)
        });
        let frame = match (voice, subject, object) {
            (Some(v), Some(s), _) => format!("{} who {{}} {}", article(v), article(&s)),
            (None, Some(s), Some(o)) => format!("{} who {{}} {}", article(&s), article(&o)),
            (None, Some(s), None) => format!("{} who {{}}", article(&s)),
            _ => format!("{} whose {} is {{}}", article(&on), f.attribute),
        };
        use understanding_vocab::ontology::decl::Force;
        let act = decl
            .and_then(|d| d.force)
            .map(|force| match force {
                Force::Assertive => "says",
                Force::Directive => "asks",
                Force::Declaration => "declares",
                Force::Commissive => "promises",
            })
            .filter(|act| !values.iter().any(|v| fold(v) == fold(act)));
        out.push(ValueAsk {
            on,
            in_words,
            words,
            values,
            chosen,
            frame,
            act,
            filter: f,
        });
    }
    out
}

/// Whole words of `hay` (folded), at the first place `needle` stands in them.
fn word_at(hay: &[String], needle: &str) -> Option<usize> {
    let n: Vec<String> = fold(needle)
        .split_whitespace()
        .map(str::to_string)
        .collect();
    (!n.is_empty())
        .then(|| hay.windows(n.len()).position(|w| w == n.as_slice()))
        .flatten()
}

/// Each filter of `q` that picks a listed value of the asked statements with
/// the verb the question ties their named subject to them by: (the type,
/// the filter, the filter in words, why). The rule, read from the question's
/// structure and the declared parties, not from any word: a listed value
/// says how a statement's subject stands to its other party ('holds' a
/// theory, 'rejects' it). When the question asks for the statements
/// themselves by their declared name ("What views ..."), names their subject
/// as the verb's own subject ("does Chalmers hold") and names none of their
/// other parties, the verb has no object but the asked statements: it is the
/// question's own verb, saying the statements are the subject's, and asks
/// for no one value. Where the question gives the verb that other party
/// ("Who holds a higher-order theory?", "Who rejects epiphenomenalism?") or
/// asks for someone by it, the statements are not the target, and the value
/// is the verb's reading, checked by [`value_asks`]. Why: "What views does
/// Chalmers hold?" was written with stance 'holds' cited by "hold" on 3 of 3
/// asks (sep-consciousness-doc, 2026-12-07) and answered 4 of his 16 views
/// `stated`; the meaning check passes it, because "hold" holds the value's
/// own word. Not separated by this rule: "What views does Chalmers reject?",
/// where the verb does mean a value; its query is refused, retried, and if
/// the writer keeps it, run without it with the drop named in `asked_as`.
pub fn question_verb_values(
    q: &understanding_atlas::atlas_traversal::typed::TypedQuery,
    policies: &corpus_engine::enrichment::ontology::OntologyPolicies,
    question: &str,
) -> Vec<(
    String,
    understanding_atlas::atlas_traversal::typed::AttrFilter,
    String,
    String,
)> {
    use corpus_engine::enrichment::ontology::{AttrFamily, TypeIndex};
    use understanding_atlas::atlas_traversal::typed::{FilterOp, Scalar};
    let t = q.target_type.as_str();
    let index = TypeIndex::from_policies(policies);
    let Some(decl) = index
        .get(t)
        .filter(|d| d.kind == understanding_vocab::ontology::decl::TypeKind::Claim)
    else {
        return Vec::new();
    };
    let words: Vec<String> = fold(question)
        .split_whitespace()
        .map(str::to_string)
        .collect();
    // The question asks for the statements by their declared name.
    if word_at(&words, t)
        .or_else(|| word_at(&words, &format!("{t}s")))
        .is_none()
    {
        return Vec::new();
    }
    let joined = |rel: &str| {
        q.relations
            .iter()
            .filter(|r| !r.negate && r.relation == rel)
            .collect::<Vec<_>>()
    };
    // Their subject, named.
    let subject: Vec<String> = joined(&format!("{t}.subject"))
        .iter()
        .filter_map(|r| r.other_name.clone())
        .collect();
    if subject.is_empty() || decl.subject.is_none() {
        return Vec::new();
    }
    // None of their other parties is in the query.
    let attrs = index.effective_attributes(t);
    let parties: Vec<&str> = attrs
        .iter()
        .filter(|a| matches!(a.family, AttrFamily::Ref { .. }))
        .map(|a| a.name.as_str())
        .collect();
    if parties
        .iter()
        .any(|p| !joined(&format!("{t}.{p}")).is_empty())
    {
        return Vec::new();
    }
    let mut out = Vec::new();
    for f in &q.filters {
        let (FilterOp::Eq, false, Scalar::Text(value)) = (f.op, f.negate, &f.value) else {
            continue;
        };
        let listed = attrs.iter().any(|a| {
            a.name == f.attribute
                && matches!(&a.family, AttrFamily::Text { values } if values.iter().any(|v| fold(v) == fold(value)))
        });
        let Some(cited) = f
            .asked_by
            .as_deref()
            .map(str::trim)
            .filter(|w| !w.is_empty())
        else {
            continue;
        };
        let Some(verb) = word_at(&words, cited) else {
            continue;
        };
        // The named subject is the verb's own subject: its name stands
        // before the verb ("does Chalmers hold"), not after it ("which
        // judgements condemn the Church").
        let before = subject
            .iter()
            .filter_map(|n| word_at(&words, n))
            .any(|at| at < verb);
        if !listed || !before {
            continue;
        }
        let in_words = format!("with {} '{value}'", f.attribute);
        let why = format!(
            "the query asks for each {t} {in_words} as asked by \"{cited}\", but \"{cited}\" is the question's own verb: it asks for the {t}s of '{}' and names none of their {}, so \"{cited}\" says the {t}s are theirs and picks no one {} value. Leave the condition out and the rows show each {}; keep it only if other words of the question ask for that value.",
            subject.join("', '"),
            parties.join(" or "),
            f.attribute,
            f.attribute,
        );
        out.push((t.to_string(), f.clone(), in_words, why));
    }
    out
}

/// Whether the words embedded as `asked` mean the value `chosen` of
/// `values` (each embedded in the same frame): no sibling is nearer by
/// [`VALUE_MARGIN`] or more, and at most one sibling is within the margin of
/// it either way. One is allowed because an embedding does not carry a
/// statement's direction: "marry" reads 'husband of' 0.844 and 'wife of' 0.827
/// (brothers-karamazov-book-1-doc), and which side is the side check's
/// (`ontology_query::sides_reversed`). Two or more mean the words name a
/// family of values, not one: "take" reads 'predicts' 0.877, 'defines' 0.875,
/// 'advocates' 0.862. `Err` names the nearest sibling and both cosines.
pub fn means(asked: &[f32], values: &[Vec<f32>], chosen: usize) -> Result<(), (usize, f32, f32)> {
    let at = cosine(asked, &values[chosen]);
    let siblings: Vec<(usize, f32)> = values
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != chosen)
        .map(|(i, v)| (i, cosine(asked, v)))
        .collect();
    let Some(&(i, c)) = siblings.iter().max_by(|a, b| a.1.total_cmp(&b.1)) else {
        return Ok(());
    };
    let near = siblings
        .iter()
        .filter(|(_, s)| *s > at - VALUE_MARGIN)
        .count();
    if c >= at + VALUE_MARGIN || near >= 2 {
        return Err((i, c, at));
    }
    Ok(())
}

impl Embedder {
    /// The asks whose cited words do not mean their value ([`means`]), each
    /// with why, in words the query writer is shown on its retry. `Err` when
    /// the embedding service fails: the values were not checked, which the
    /// caller says.
    pub async fn unmeant(&self, asks: Vec<ValueAsk>) -> Result<Vec<(ValueAsk, String)>, String> {
        let mut out = Vec::new();
        for a in asks {
            let mut texts = vec![a.frame.replace("{}", &a.words)];
            texts.extend(a.values.iter().map(|v| a.frame.replace("{}", v)));
            texts.extend(a.act.map(|act| a.frame.replace("{}", act)));
            let v = self
                .client
                .embed_batch(&texts)
                .await
                .map_err(|e| format!("the embedding service failed: {e}"))?;
            if v.len() != texts.len() {
                return Err("the embedding service answered a different number of vectors".into());
            }
            let values = &v[1..=a.values.len()];
            // Words nearer the statement's own act than the value ("said
            // about" to 'says' over 'describes') ask for the statements.
            if let (Some(act), Some(av)) = (a.act, v.get(a.values.len() + 1)) {
                let (to_act, to_value) = (cosine(&v[0], av), cosine(&v[0], &values[a.chosen]));
                if to_act >= to_value {
                    let why = format!(
                        "the query asks for each {} {} as asked by \"{}\", but \"{}\" names what a {} is, not one of its listed values ({}): read by meaning ({}), it is nearer '{act}' ({to_act:.3}) than '{}' ({to_value:.3}). Leave the condition out and the rows show each value.",
                        a.on,
                        a.in_words,
                        a.words,
                        a.words,
                        a.on,
                        a.values.join(", "),
                        self.model,
                        a.values[a.chosen],
                    );
                    out.push((a, why));
                    continue;
                }
            }
            if let Err((rival, rc, at)) = means(&v[0], values, a.chosen) {
                let why = format!(
                    "the query asks for each {} {} as asked by \"{}\", but \"{}\" does not mean '{}' of the listed values ({}): read by meaning ({}), it is as near or nearer '{}' ({rc:.3}) than '{}' ({at:.3}). A listed value is asked for only by words that mean it; if the question asks for no one value, leave the condition out and the rows show each value.",
                    a.on,
                    a.in_words,
                    a.words,
                    a.words,
                    a.values[a.chosen],
                    a.values.join(", "),
                    self.model,
                    a.values[rival],
                    a.values[a.chosen],
                );
                out.push((a, why));
            }
        }
        Ok(out)
    }
}

/// Say in the answer what was read by meaning: a note per name, the readings
/// in `read_by_meaning`, and the query in words naming the question's name.
pub fn mark(out: &mut Value, read: &[Value]) {
    if read.is_empty() {
        return;
    }
    let mut notes = Vec::new();
    let mut said = Vec::new();
    for r in read {
        let name = r["name"].as_str().unwrap_or_default();
        let t = r["type"].as_str().unwrap_or_default();
        match r["read_as"].as_str() {
            Some(as_name) => {
                let next = match &r["next"] {
                    Value::Null => String::new(),
                    n => format!(
                        "; the next nearest, '{}', {}",
                        n["record"].as_str().unwrap_or_default(),
                        n["cosine"]
                    ),
                };
                notes.push(format!(
                    "'{name}' names no {t} record by its words; it is read BY MEANING as '{as_name}' (cosine {} with {}{next}). A match by meaning is looser than a name: the rows are what the record states of '{as_name}', which may be broader or narrower than '{name}'.",
                    r["cosine"],
                    r["model"].as_str().unwrap_or_default()
                ));
                said.push(format!("'{name}' read by meaning as '{as_name}'"));
            }
            None => notes.push(format!(
                "'{name}' was not read by meaning: {}.",
                r["why"].as_str().unwrap_or_default()
            )),
        }
    }
    match out["notes"].as_array_mut() {
        Some(n) => n.extend(notes.into_iter().map(Value::from)),
        None => out["notes"] = json!(notes),
    }
    if !said.is_empty() {
        if let Some(a) = out["asked_as"].as_str() {
            out["asked_as"] = json!(format!("{a} ({})", said.join("; ")));
        }
    }
    out["read_by_meaning"] = json!(read);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(name: &str, v: &[f32]) -> (String, Vec<Vec<f32>>) {
        (name.to_string(), vec![v.to_vec()])
    }

    #[test]
    fn a_near_record_clearly_nearer_than_the_next_is_read_and_close_ones_are_not() {
        let asked = [1.0, 0.0];
        // cos 0.95 against 0.6: read.
        let near = [0.95, (1.0f32 - 0.95 * 0.95).sqrt()];
        let far = [0.6, 0.8];
        let r = pick(&asked, &[rec("taxation", &near), rec("money", &far)]).expect("read");
        assert_eq!(r.record, "taxation");
        // Two near records: nothing is read.
        let also = [0.93, (1.0f32 - 0.93 * 0.93).sqrt()];
        assert!(pick(&asked, &[rec("a", &near), rec("b", &also)]).is_none());
        // Nothing near enough: nothing is read.
        assert!(pick(&asked, &[rec("money", &far)]).is_none());
    }

    /// Unit vector at `cos` from [1, 0].
    fn at(cos: f32) -> Vec<f32> {
        vec![cos, (1.0 - cos * cos).sqrt()]
    }

    /// The cited words mean the value they pick when no sibling is clearly
    /// nearer and at most one (a converse) is as near. The cosines are the
    /// ones measured with qwen3-embedding-0.6b in the frames "a person who {}
    /// an idea" (common-sense-doc's stance values) and "a character who {} a
    /// character" (brothers-karamazov-book-1-doc's kinship ties), 2026-12-07.
    #[test]
    fn cited_words_mean_a_listed_value_only_when_it_is_clearly_their_nearest() {
        let asked = [1.0, 0.0];
        // "take": advocates 0.862, opposes 0.757, defines 0.875, explains
        // 0.790, predicts 0.877. Not 'advocates'.
        let take = [at(0.862), at(0.757), at(0.875), at(0.790), at(0.877)];
        assert_eq!(means(&asked, &take, 0).map_err(|e| e.0), Err(4));
        // "argues for": advocates 0.946, the next 0.860. 'advocates'.
        let argues = [at(0.946), at(0.860), at(0.832), at(0.845), at(0.804)];
        assert_eq!(means(&asked, &argues, 0), Ok(()));
        // "positions": 'advocates' 0.887, with 'defines' 0.882 and 'predicts'
        // 0.864 as near: not one value.
        let positions = [at(0.887), at(0.782), at(0.882), at(0.836), at(0.864)];
        assert!(means(&asked, &positions, 0).is_err());
        // "rejects" for 'advocates': 'opposes' is nearer by 0.089.
        let rejects = [at(0.841), at(0.930), at(0.798), at(0.723), at(0.768)];
        assert_eq!(means(&asked, &rejects, 0).map_err(|e| e.0), Err(1));
        // "marry" for 'wife of': only its converse 'husband of' is as near
        // (0.844 to 0.827); the rest 0.739 and under.
        let marry = [at(0.827), at(0.844), at(0.739), at(0.705), at(0.642)];
        assert_eq!(means(&asked, &marry, 0), Ok(()));
    }

    /// Which filters are read by meaning: a listed value cited by words that
    /// do not hold it, in a frame made of the statement's declared parties.
    #[test]
    fn a_listed_value_cited_by_other_words_is_read_in_the_statements_frame() {
        let policies =
            serde_json::from_value::<understanding_vocab::ontology::decl::OntologyV1>(json!({ "types": [
                { "name": "person", "kind": "entity" },
                { "name": "idea", "kind": "entity" },
                { "name": "position", "kind": "claim", "force": "assertive", "subject": "person",
                  "attributes": [{ "name": "idea", "type": "ref", "of": "idea" },
                                 { "name": "stance", "type": "text", "values": ["advocates", "opposes"] },
                                 { "name": "gloss", "type": "text" }] },
            ]}))
            .unwrap()
            .into_policies();
        let q = |filters: Value| -> understanding_atlas::atlas_traversal::typed::TypedQuery {
            serde_json::from_value(json!({ "target_type": "position", "filters": filters }))
                .unwrap()
        };
        let asks = value_asks(
            &q(
                json!([{ "attribute": "stance", "op": "eq", "value": "advocates", "asked_by": "take" }]),
            ),
            &policies,
        );
        assert_eq!(asks.len(), 1);
        assert_eq!(asks[0].frame, "a person who {} an idea");
        assert_eq!(
            (asks[0].chosen, asks[0].in_words.as_str()),
            (0, "with stance 'advocates'")
        );
        // The value's own words, a free-text attribute, a negation and an
        // uncited filter are not read here.
        for f in [
            json!({ "attribute": "stance", "op": "eq", "value": "opposes", "asked_by": "who opposes" }),
            json!({ "attribute": "gloss", "op": "eq", "value": "x", "asked_by": "take" }),
            json!({ "attribute": "stance", "op": "eq", "value": "advocates", "negate": true, "asked_by": "not" }),
            json!({ "attribute": "stance", "op": "eq", "value": "advocates" }),
        ] {
            assert!(value_asks(&q(json!([f])), &policies).is_empty(), "{f}");
        }
        assert_eq!(asks[0].act, Some("says"));
    }

    /// With a declared voice the speaker does the verb and the subject is
    /// what it is done to, and the statement's own act ("says") is read
    /// beside the values: "What has Nancy Pelosi said about Medicaid?" cited
    /// "said about" for stance 'describes' (congress-trades-mini, 2026-12-08),
    /// and the rows emptied to "not searched".
    #[test]
    fn a_voiced_statement_is_read_as_its_speakers_act_on_its_subject() {
        let policies = serde_json::from_value::<understanding_vocab::ontology::decl::OntologyV1>(
            json!({ "voices": { "attributed_to": ["member"] }, "types": [
                { "name": "member", "kind": "entity" },
                { "name": "issue", "kind": "entity" },
                { "name": "issue_position", "kind": "claim", "force": "assertive", "subject": "issue",
                  "attributes": [{ "name": "stance", "type": "text", "values": ["supports", "opposes", "describes"] }] },
            ]}),
        )
        .unwrap()
        .into_policies();
        let q: understanding_atlas::atlas_traversal::typed::TypedQuery = serde_json::from_value(json!({
            "target_type": "issue_position",
            "filters": [{ "attribute": "stance", "op": "eq", "value": "describes", "asked_by": "said about" }]
        }))
        .unwrap();
        let asks = value_asks(&q, &policies);
        assert_eq!(asks.len(), 1);
        assert_eq!(asks[0].frame, "a member who {} an issue");
        assert_eq!(asks[0].act, Some("says"));
    }

    /// A listed value on the asked statements, cited by the verb that ties
    /// their named subject to them while no other party of theirs is asked,
    /// is the question's own verb; where the verb has another party to stand
    /// to, or the statements are not what is asked for, it is not.
    #[test]
    fn the_verb_that_makes_the_asked_statements_their_subjects_picks_no_value() {
        let policies =
            serde_json::from_value::<understanding_vocab::ontology::decl::OntologyV1>(json!({ "types": [
                { "name": "person", "kind": "entity" },
                { "name": "theory", "kind": "entity" },
                { "name": "body", "kind": "entity" },
                { "name": "idea", "kind": "entity" },
                { "name": "view", "kind": "claim", "force": "assertive", "subject": "person",
                  "attributes": [{ "name": "theory", "type": "ref", "of": "theory" },
                                 { "name": "stance", "type": "text", "values": ["holds", "proposes", "rejects"] }] },
                { "name": "judgement", "kind": "claim", "force": "assertive", "subject": "body",
                  "attributes": [{ "name": "concerning", "type": "ref", "of": "idea" },
                                 { "name": "verdict", "type": "text", "values": ["praises", "condemns"] }] },
            ]}))
            .unwrap()
            .into_policies();
        let q = |v: Value| -> understanding_atlas::atlas_traversal::typed::TypedQuery {
            serde_json::from_value(v).unwrap()
        };
        let stance = |value: &str, by: &str| json!({ "attribute": "stance", "op": "eq", "value": value, "negate": false, "asked_by": by });
        let chalmers =
            json!({ "relation": "view.subject", "other_type": "person", "other_name": "Chalmers" });
        // "What views does Chalmers hold?": the question's own verb.
        let held = question_verb_values(
            &q(
                json!({ "target_type": "view", "filters": [stance("holds", "hold")], "relations": [chalmers] }),
            ),
            &policies,
            "What views does Chalmers hold?",
        );
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].2, "with stance 'holds'");
        assert!(
            held[0].3.contains("\"hold\" is the question's own verb"),
            "{}",
            held[0].3
        );
        // The verb has the theory to stand to: a value may be meant.
        let on = json!({ "relation": "view.theory", "other_type": "theory", "other_name": "physicalism" });
        assert!(question_verb_values(
            &q(json!({ "target_type": "view", "filters": [stance("holds", "hold")], "relations": [chalmers, on] })),
            &policies,
            "What views does Chalmers hold on physicalism?",
        )
        .is_empty());
        // The person is asked for, the view is the way to them.
        for (question, value, by, theory) in [
            (
                "Who holds a higher-order theory?",
                "holds",
                "holds",
                "higher-order theory",
            ),
            (
                "Who rejects epiphenomenalism?",
                "rejects",
                "rejects",
                "epiphenomenalism",
            ),
        ] {
            let asked = q(json!({ "target_type": "person", "relations": [{
                "relation": "view.subject", "other_type": "view", "where": {
                    "filters": [stance(value, by)],
                    "relations": [{ "relation": "view.theory", "other_type": "theory", "other_name": theory }] } }] }));
            assert!(
                question_verb_values(&asked, &policies, question).is_empty(),
                "{question}"
            );
        }
        // The named subject is the verb's object, not its subject.
        let church = json!({ "relation": "judgement.subject", "other_type": "body", "other_name": "the Church" });
        let condemn = json!({ "attribute": "verdict", "op": "eq", "value": "condemns", "negate": false, "asked_by": "condemn" });
        assert!(question_verb_values(
            &q(json!({ "target_type": "judgement", "filters": [condemn], "relations": [church] })),
            &policies,
            "Which judgements condemn the Church?",
        )
        .is_empty());
        // The statements not asked for by their name.
        assert!(question_verb_values(
            &q(json!({ "target_type": "view", "filters": [stance("holds", "hold")], "relations": [chalmers] })),
            &policies,
            "What does Chalmers hold?",
        )
        .is_empty());
    }

    #[test]
    fn a_reading_by_meaning_is_said_in_the_notes_the_words_and_the_result() {
        let mut out = json!({ "notes": [], "asked_as": "every position: linked by position.idea to the idea named 'taxation'" });
        let read = vec![
            json!({ "name": "paying taxes", "type": "idea", "read_as": "taxation", "cosine": 0.889, "next": { "record": "money", "cosine": 0.718 }, "model": "qwen3-embedding-0.6b" }),
        ];
        mark(&mut out, &read);
        let notes = out["notes"][0].as_str().unwrap();
        assert!(
            notes.contains("read BY MEANING as 'taxation' (cosine 0.889"),
            "{notes}"
        );
        assert!(
            out["asked_as"]
                .as_str()
                .unwrap()
                .ends_with("('paying taxes' read by meaning as 'taxation')")
        );
        assert_eq!(out["read_by_meaning"][0]["read_as"], "taxation");
    }
}
