// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ask` of a record with no graph: an answer from its passages
//! (docs/UI_LAYER_SPEC.md §7.2 and §8; the operator's yes, 2026-12-20).
//!
//! Why: `ceek add <folder>` gives a record that can be searched and read, and
//! `ask` refused it until its owner declared typed records, which the owner
//! of a plain folder does not do. So the commonest question, one fact out of
//! one's own files, had no answer.
//!
//! The model reads; code searches and checks:
//!
//! 1. The model is shown the question and the names of the record's
//!    documents, and names what to search for.
//! 2. Code runs those searches and the question itself, by word and (when an
//!    embedder is given) by meaning, and numbers the passages found.
//! 3. The model answers from the passages: each statement with the words of
//!    the passages it rests on, what it did not find, and what else to
//!    search for. While it asks for more, steps 2 and 3 run again, at most
//!    [`ROUNDS`] times.
//! 4. Code looks for each quoted phrase in the document it is said to be in.
//!    A statement none of whose phrases is there is taken out of the answer
//!    and listed as such. A phrase that is there gets the token that cites
//!    it, which `check` opens.
//!
//! What this is not: an answer from the graph. The words are in the file, but
//! that they mean what the statement says is the model's reading, so the
//! answer word is `read`, never `stated`; and nothing found means nothing
//! found by the searches listed, never that the record says nothing.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use corpus_engine::enrichment::pipeline::ChatPrompt;
use corpus_index::chunkers::title_unheaded;
use corpus_index::index::CorpusIndex;
use serde::Deserialize;
use serde_json::{Value, json};
use sovereign_enrichment_build::inference_client::DaemonInferenceClient;

use crate::gather::{self, Doc};
use crate::meaning::Embedder;

/// Times the model may ask for more passages and answer again.
const ROUNDS: usize = 3;
/// Searches taken from one reply.
const SEARCHES: usize = 8;
/// Passages each search adds.
const PER_SEARCH: usize = 6;
/// Characters of passages the model is shown at once: about 12,000 tokens, so
/// a model with a 32k-token window holds them, the question and its reply.
const PASSAGE_CHARS: usize = 48_000;
/// Characters of the list of documents shown beside the question.
const LIST_CHARS: usize = 8_000;
/// Characters two overlapping passages may make together and still be shown as
/// one, so a long run of one document cannot take all the room.
const JOINED: usize = 8_000;
/// Characters either side of a word found.
const AROUND: usize = 400;
const MAX_TOKENS: u32 = 4_000;

const PLAN: &str = "You help a person find something in their own files. You are given their question and \
the names of the files. Reply with what to search the files for. `searches` are short phrases in the words \
the files themselves would use: write the thing asked for in several different ways, and one phrase for each \
part of the question. `words` are exact names, numbers or terms that must appear, each one to three words. \
Do not answer the question.";

const ANSWER: &str = "You answer a person's question from passages of their own files, and from nothing else. \
Each passage has a number and says which file it is from.\n\
- Write `statements` that together answer the question, each one or two plain sentences. Put the direct answer first.\n\
- Under each statement give `quotes`: the passage's number and a short phrase copied from it exactly, letter \
for letter, that shows the statement is true. A statement that rests on two files quotes both.\n\
- If the question asks for a list or a count, give every item the passages hold, one statement each, then the count.\n\
- If two passages disagree, or one replaces another, say so and say which is later.\n\
- If the passages do not hold the answer, or only part of it, say in `not_found` what is missing. Do not guess \
and do not use what you know from elsewhere.\n\
- `holds_answer` is true when the statements answer the question, in whole or in part, and false when they only \
say what the passages are about or that the answer is not there.\n\
- If other passages might hold what is missing, or the list may go on, give `search_more`: new phrases to \
search for. Otherwise leave it empty.";

/// A passage shown to the model.
struct Passage {
    /// The document it is from, in the record's list.
    doc: usize,
    /// Where it runs in the document's text, in characters.
    start: usize,
    end: usize,
    /// How strongly the searches point here: one for the best passage of a
    /// search and less for each after it, added up over the searches.
    weight: f64,
}

#[derive(Deserialize)]
struct Plan {
    #[serde(default)]
    searches: Vec<String>,
    #[serde(default)]
    words: Vec<String>,
}

#[derive(Deserialize, Default)]
struct Reply {
    #[serde(default)]
    statements: Vec<Statement>,
    #[serde(default)]
    not_found: String,
    /// Whether the statements answer the question. A model asked for
    /// statements writes "the passages do not say" as one, with a true quote
    /// under it, and that is not an answer.
    #[serde(default)]
    holds_answer: bool,
    #[serde(default)]
    search_more: Vec<String>,
}

#[derive(Deserialize)]
struct Statement {
    text: String,
    #[serde(default)]
    quotes: Vec<Quote>,
}

#[derive(Deserialize)]
struct Quote {
    passage: usize,
    words: String,
}

/// The answer to `question` from the passages of `corpus`, whose index is at
/// `index`. `Err` says why there is none: the documents could not be read, or
/// a model call failed.
pub async fn answer(
    corpus: &str,
    index: &Path,
    question: &str,
    model: &str,
    client: &DaemonInferenceClient,
    embedder: Option<&Embedder>,
) -> Result<Value, String> {
    let docs = gather::load_kept(index)?;
    let opened = CorpusIndex::open(index)
        .await
        .map_err(|e| format!("opening {corpus}: {e}"))?;
    let files = listed(&docs);
    let mut calls = 1u32;
    let plan: Plan = ask_model(
        client,
        PLAN,
        format!("Question: {question}\n\nFiles:\n{files}"),
        "searches",
        json!({
            "type": "object",
            "properties": {
                "searches": { "type": "array", "maxItems": SEARCHES, "items": { "type": "string" } },
                "words": { "type": "array", "maxItems": SEARCHES, "items": { "type": "string" } }
            },
            "required": ["searches", "words"]
        }),
    )
    .await?;

    let mut found: Vec<Passage> = Vec::new();
    let mut searched: Vec<Value> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    if embedder.is_none() {
        notes.push(
            "The record was searched by word only: no embedding model was given.".to_string(),
        );
    }
    let mut asked: HashSet<String> = HashSet::new();
    let mut phrases = vec![question.to_string()];
    phrases.extend(plan.searches.into_iter().take(SEARCHES));
    let mut words: Vec<String> = plan.words.into_iter().take(SEARCHES).collect();
    let mut reply = Reply::default();
    let mut left_out = 0;
    let mut unplaced = 0;
    for _ in 0..ROUNDS {
        let before = size(&found);
        for word in std::mem::take(&mut words) {
            if asked.insert(format!("w:{}", word.to_lowercase())) && !word.trim().is_empty() {
                let n = by_word(&docs, &word, &mut found);
                searched.push(json!({ "for": word, "how": "word", "documents": n }));
            }
        }
        for phrase in std::mem::take(&mut phrases) {
            if !asked.insert(phrase.to_lowercase()) || phrase.trim().is_empty() {
                continue;
            }
            let vector = match embedder {
                None => Vec::new(),
                Some(e) => match e.client.embed_one(&as_question(&e.model, &phrase)).await {
                    Ok(v) => v,
                    Err(why) => {
                        notes.push(format!(
                            "\"{phrase}\" was searched by word only: the embedding service failed ({why})."
                        ));
                        Vec::new()
                    }
                },
            };
            let hits = opened
                .search(&vector, &phrase, PER_SEARCH)
                .await
                .map_err(|e| format!("searching {corpus}: {e}"))?;
            let (n, lost) = by_chunk(&opened, &docs, &hits, &mut found).await?;
            unplaced += lost;
            let how = if vector.is_empty() { "word" } else { "meaning" };
            searched.push(json!({ "for": phrase, "how": how, "documents": n }));
        }
        if size(&found) == before && calls > 1 {
            break;
        }
        let (shown, over) = shown(&docs, &found);
        left_out = over;
        calls += 1;
        reply = ask_model(
            client,
            ANSWER,
            format!("Question: {question}\n\nPassages:\n\n{shown}\n\nQuestion: {question}"),
            "answer",
            json!({
                "type": "object",
                "properties": {
                    "statements": { "type": "array", "items": {
                        "type": "object",
                        "properties": {
                            "text": { "type": "string" },
                            "quotes": { "type": "array", "items": {
                                "type": "object",
                                "properties": {
                                    "passage": { "type": "integer" },
                                    "words": { "type": "string" }
                                },
                                "required": ["passage", "words"]
                            } }
                        },
                        "required": ["text", "quotes"]
                    } },
                    "not_found": { "type": "string" },
                    "holds_answer": { "type": "boolean" },
                    "search_more": { "type": "array", "maxItems": SEARCHES, "items": { "type": "string" } }
                },
                "required": ["statements", "not_found", "holds_answer", "search_more"]
            }),
        )
        .await?;
        phrases = std::mem::take(&mut reply.search_more);
        phrases.truncate(SEARCHES);
        if phrases.is_empty() {
            break;
        }
    }
    if left_out > 0 {
        notes.push(format!(
            "{left_out} of the {} passages found did not fit what the model reads at once and were not read.",
            found.len()
        ));
    }
    if unplaced > 0 {
        notes.push(format!(
            "{unplaced} passage(s) the search returned could not be found in the stored text and were not read."
        ));
    }
    let mut out = held(corpus, &docs, &found, reply);
    out["corpus"] = json!(corpus);
    out["question"] = json!(question);
    out["searched"] = json!({ "documents_in_record": docs.len(), "searches": searched });
    out["read_by"] = json!({ "model": model, "calls": calls });
    out["notes"] = json!(notes);
    Ok(out)
}

/// `phrase` as the embedding model takes a question. Some models are trained to
/// read a question behind an instruction that a passage does not carry; the
/// engine's table says which. One it does not know gets the phrase alone.
fn as_question(model: &str, phrase: &str) -> String {
    match oicp_types::embed_quirks::EmbedQuirks::for_model_stem(model) {
        Some((_, q)) => format!("{}{phrase}", q.query_instruction),
        None => phrase.to_string(),
    }
}

/// One call whose reply must be JSON of `schema`; a reply that is not is
/// asked for once more.
async fn ask_model<T: serde::de::DeserializeOwned>(
    client: &DaemonInferenceClient,
    system: &str,
    user: String,
    name: &str,
    schema: Value,
) -> Result<T, String> {
    let prompt = ChatPrompt {
        system: system.to_string(),
        user,
        response_schema: Some(schema),
        response_schema_name: Some(name.to_string()),
        phase_id: None,
        max_output_tokens: Some(MAX_TOKENS),
        temperature: Some(0.0),
        thinking_tokens: Some(0),
    };
    let mut why = String::new();
    for _ in 0..2 {
        let reply = client.complete(&prompt).await.map_err(|e| e.to_string())?;
        let body = match (reply.find('{'), reply.rfind('}')) {
            (Some(a), Some(b)) if a < b => &reply[a..=b],
            _ => reply.as_str(),
        };
        match serde_json::from_str(body) {
            Ok(v) => return Ok(v),
            Err(e) => why = e.to_string(),
        }
    }
    Err(format!(
        "the model's reply was not the JSON asked for, twice ({why})"
    ))
}

/// What a passage says it is from: the document's name, its title when that
/// says more, and its date.
fn heading(d: &Doc) -> String {
    let mut out = d.source.clone();
    if let Some(t) = d.title.as_deref() {
        if !t.trim().is_empty() && !d.source.contains(t) {
            out.push_str(&format!(" ({t})"));
        }
    }
    if let Some(date) = gather::field(d, "date").filter(|v| !v.is_null()) {
        out.push_str(&format!(", {}", gather::as_text(&date)));
    }
    out
}

/// The record's documents by name, one line each, a document in parts once.
fn listed(docs: &[Doc]) -> String {
    let mut out = String::new();
    let mut seen = HashSet::new();
    let names: Vec<&Doc> = docs.iter().filter(|d| seen.insert(&d.source)).collect();
    for (i, d) in names.iter().enumerate() {
        let line = heading(d);
        if out.len() + line.len() > LIST_CHARS {
            out.push_str(&format!("(and {} more)\n", names.len() - i));
            break;
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// Add a passage, joined to one it overlaps in the same document unless the
/// two would be longer than [`JOINED`].
fn add(found: &mut Vec<Passage>, new: Passage) {
    let joins = |p: &Passage| {
        let together = p.end.max(new.end) - p.start.min(new.start);
        p.doc == new.doc
            && new.start <= p.end
            && p.start <= new.end
            && together <= JOINED.max(p.end - p.start)
    };
    match found.iter_mut().find(|p| joins(p)) {
        Some(p) => {
            p.start = p.start.min(new.start);
            p.end = p.end.max(new.end);
            p.weight += new.weight;
        }
        None => found.push(new),
    }
}

/// Add the places `word` stands in, the first of each document, at most
/// [`PER_SEARCH`]; the number of documents holding it. A word few documents
/// hold says more about where to look than one that is everywhere.
fn by_word(docs: &[Doc], word: &str, found: &mut Vec<Passage>) -> usize {
    let first: Vec<(usize, usize, usize)> = docs
        .iter()
        .enumerate()
        .filter_map(|(doc, d)| {
            let (a, b) = *gather::find_term(&d.text, word).first()?;
            Some((doc, a, b))
        })
        .collect();
    for &(doc, a, b) in first.iter().take(PER_SEARCH) {
        add(
            found,
            Passage {
                doc,
                start: a.saturating_sub(AROUND),
                end: (b + AROUND).min(docs[doc].text.chars().count()),
                weight: 1.0 / first.len() as f64,
            },
        );
    }
    first.len()
}

/// Characters of all the passages: it grows when a search adds a passage and
/// when it lengthens one, which their number does not.
fn size(found: &[Passage]) -> usize {
    found.iter().map(|p| p.end - p.start).sum()
}

/// Where a chunk of `text` stands in it, in characters. The index keeps a
/// chunk under its document's title, which is not in the text there.
fn chunk_place(text: &str, title: Option<&str>, chunk: &str) -> Option<(usize, usize)> {
    let own = title_unheaded(title, chunk).trim();
    let at = text.find(own).filter(|_| !own.is_empty())?;
    let start = text[..at].chars().count();
    Some((start, start + own.chars().count()))
}

/// Add the chunks a search returned, each at its place in its document; the
/// number of documents they are from, and of chunks that have no place.
async fn by_chunk(
    index: &CorpusIndex,
    docs: &[Doc],
    hits: &[corpus_index::types::ScoredChunk],
    found: &mut Vec<Passage>,
) -> Result<(usize, usize), String> {
    let ids: Vec<u64> = hits.iter().filter_map(|h| h.chunk_id).collect();
    let texts = index
        .chunk_text_sha256s(&ids)
        .await
        .map_err(|e| e.to_string())?;
    let mut from = HashSet::new();
    let mut lost = 0;
    for (rank, hit) in hits.iter().enumerate() {
        let Some(sha) = hit.chunk_id.and_then(|id| texts.get(&id)) else {
            lost += 1;
            continue;
        };
        let sha = sha.to_hex();
        let Some((doc, d)) = docs
            .iter()
            .enumerate()
            .find(|(_, d)| sha.starts_with(&d.key))
        else {
            lost += 1;
            continue;
        };
        let Some((start, end)) = chunk_place(&d.text, hit.title.as_deref(), &hit.content) else {
            lost += 1;
            continue;
        };
        from.insert(doc);
        let weight = 1.0 / (rank + 1) as f64;
        add(
            found,
            Passage {
                doc,
                start,
                end,
                weight,
            },
        );
    }
    Ok((from.len(), lost))
}

/// The passages as the model reads them, each under its number from 1: those
/// the searches point to most strongly, up to [`PASSAGE_CHARS`], in the order
/// they were found; and how many did not fit.
fn shown(docs: &[Doc], found: &[Passage]) -> (String, usize) {
    let mut order: Vec<usize> = (0..found.len()).collect();
    order.sort_by(|a, b| found[*b].weight.total_cmp(&found[*a].weight));
    let mut used = 0;
    let mut fits: Vec<usize> = Vec::new();
    for i in order {
        let long = found[i].end - found[i].start;
        if used + long <= PASSAGE_CHARS || used == 0 {
            used += long;
            fits.push(i);
        }
    }
    fits.sort_unstable();
    let mut out = String::new();
    for &i in &fits {
        let p = &found[i];
        let d = &docs[p.doc];
        let text: String = d.text.chars().skip(p.start).take(p.end - p.start).collect();
        out.push_str(&format!("[{}] {}\n{text}\n\n", i + 1, heading(d)));
    }
    (out, found.len() - fits.len())
}

/// The reply with each quote looked for in the document its passage is from.
fn held(corpus: &str, docs: &[Doc], found: &[Passage], reply: Reply) -> Value {
    let mut rows = Vec::new();
    let mut not_held = Vec::new();
    let mut tokens: BTreeMap<String, ()> = BTreeMap::new();
    for s in reply.statements {
        let mut cites = Vec::new();
        let mut missing = Vec::new();
        for q in &s.quotes {
            let passage = q.passage.checked_sub(1).and_then(|i| found.get(i));
            match passage.and_then(|p| Some((p, place(&docs[p.doc].text, &q.words, p.start)?))) {
                Some((p, (start, end))) => {
                    let d = &docs[p.doc];
                    let token = gather::cite(corpus, &d.key, start, end);
                    tokens.insert(token.clone(), ());
                    cites.push(json!({
                        "doc": d.source,
                        "quote": d.text.chars().skip(start).take(end - start).collect::<String>(),
                        "token": token,
                    }));
                }
                None => missing.push(q.words.clone()),
            }
        }
        if cites.is_empty() {
            not_held.push(json!({ "text": s.text, "quotes_not_in_the_file": missing }));
        } else {
            let mut row = json!({ "text": s.text, "cites": cites });
            if !missing.is_empty() {
                row["quotes_not_in_the_file"] = json!(missing);
            }
            rows.push(row);
        }
    }
    json!({
        "answer": if rows.is_empty() || !reply.holds_answer { "searched, not found" } else { "read" },
        "statements": rows,
        "not_found": reply.not_found.trim(),
        "taken_out": not_held,
    })
}

/// Where `quote` stands in `text`, in characters: the place at or after
/// `near` first, else anywhere. White space, letter case and the shape of
/// quotation marks and dashes are not compared, since a model copying a
/// phrase across a line break or out of a PDF changes them; every letter and
/// figure is.
fn place(text: &str, quote: &str, near: usize) -> Option<(usize, usize)> {
    let fold = |c: char| -> Option<char> {
        match c {
            c if c.is_whitespace() => None,
            '\u{2018}' | '\u{2019}' | '\u{201b}' => Some('\''),
            '\u{201c}' | '\u{201d}' => Some('"'),
            '\u{2010}'..='\u{2015}' | '\u{2212}' => Some('-'),
            c => c.to_lowercase().next(),
        }
    };
    let want: Vec<char> = quote.chars().filter_map(fold).collect();
    // A letter or two is in every file.
    if want.iter().filter(|c| c.is_alphanumeric()).count() < 3 {
        return None;
    }
    let have: Vec<(usize, char)> = text
        .chars()
        .enumerate()
        .filter_map(|(i, c)| Some((i, fold(c)?)))
        .collect();
    let mut first = None;
    for w in have.windows(want.len()) {
        if w.iter().map(|(_, c)| c).eq(want.iter()) {
            let at = (w[0].0, w[w.len() - 1].0 + 1);
            if at.0 >= near {
                return Some(at);
            }
            first.get_or_insert(at);
        }
    }
    first
}

/// The answer as a person reads it.
pub fn text(out: &Value) -> String {
    let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let mut t = String::new();
    let missing = s(&out["not_found"]);
    if out["answer"] == "searched, not found" {
        t.push_str("Not found by the searches below.");
        if !missing.is_empty() {
            t.push_str(&format!(" {missing}"));
        }
        t.push_str("\n\n");
        if !list(&out["statements"]).is_empty() {
            t.push_str("The nearest it read:\n\n");
        }
    }
    for row in list(&out["statements"]) {
        t.push_str(&format!("{}\n", s(&row["text"])));
        for c in list(&row["cites"]) {
            let quote = s(&c["quote"])
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            t.push_str(&format!(
                "  > {quote}\n    {} {}\n",
                s(&c["doc"]),
                s(&c["token"])
            ));
        }
        t.push('\n');
    }
    if out["answer"] != "searched, not found" && !missing.is_empty() {
        t.push_str(&format!("Not found: {missing}\n\n"));
    }
    for gone in list(&out["taken_out"]) {
        t.push_str(&format!(
            "Taken out, because the words it quoted are not in the file: {}\n\n",
            s(&gone["text"])
        ));
    }
    let searches: Vec<String> = list(&out["searched"]["searches"])
        .iter()
        .map(|q| format!("\"{}\"", s(&q["for"])))
        .collect();
    t.push_str(&format!(
        "Read by {} from passages of {} documents, found by searching for {}. Each quote was found in its \
         file; that it means what the sentence above it says is the model's reading.\n",
        s(&out["read_by"]["model"]),
        out["searched"]["documents_in_record"],
        searches.join(", "),
    ));
    for n in list(&out["notes"]) {
        t.push_str(&format!("{}\n", s(&n)));
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(source: &str, text: &str) -> Doc {
        Doc {
            key: "00112233445566ff".into(),
            source: source.into(),
            title: None,
            fields: serde_json::Map::new(),
            text: text.into(),
        }
    }

    fn said(text: &str, passage: usize, words: &str) -> Statement {
        Statement {
            text: text.into(),
            quotes: vec![Quote {
                passage,
                words: words.into(),
            }],
        }
    }

    /// The one thing code vouches for: a quote is in the file, or the
    /// statement resting on it is not in the answer.
    #[test]
    fn a_statement_whose_quote_is_not_in_the_file_is_taken_out_and_said() {
        let docs = [doc(
            "lease.txt",
            "The rent is\n$900 a month \u{2014} due on the 1st.",
        )];
        let found = [Passage {
            doc: 0,
            start: 0,
            end: 40,
            weight: 1.0,
        }];
        let out = held(
            "home",
            &docs,
            &found,
            Reply {
                statements: vec![
                    said("The rent is $900.", 1, "the rent is $900 a month - due"),
                    said("The rent is $950.", 1, "the rent is $950"),
                    said("It ends in May.", 7, "The rent is"),
                    said("It is a lease.", 1, "is"),
                ],
                holds_answer: true,
                ..Reply::default()
            },
        );
        assert_eq!(out["answer"], "read");
        assert_eq!(out["statements"].as_array().unwrap().len(), 1);
        let cite = &out["statements"][0]["cites"][0];
        assert_eq!(cite["quote"], "The rent is\n$900 a month \u{2014} due");
        assert_eq!(cite["token"], "[cite:home:text:00112233445566ff:0-30]");
        assert_eq!(out["taken_out"].as_array().unwrap().len(), 3);
        let shown = text(&out);
        assert!(
            shown.contains("Taken out") && shown.contains("$950"),
            "{shown}"
        );
    }

    #[test]
    fn nothing_that_holds_is_searched_not_found_and_never_an_answer() {
        let out = held(
            "home",
            &[],
            &[],
            Reply {
                not_found: "the deposit".into(),
                ..Reply::default()
            },
        );
        assert_eq!(out["answer"], "searched, not found");
        assert!(text(&out).starts_with("Not found by the searches below. the deposit"));
    }

    /// "The passages do not say" with a true quote under it was called an
    /// answer (two of the first two questions asked of a folder, 2026-12-21).
    #[test]
    fn a_statement_that_the_answer_is_not_there_is_not_an_answer() {
        let docs = [doc("lease.txt", "The rent is $900 a month.")];
        let found = [Passage {
            doc: 0,
            start: 0,
            end: 25,
            weight: 1.0,
        }];
        let out = held(
            "home",
            &docs,
            &found,
            Reply {
                statements: vec![said(
                    "The passages do not name the deposit.",
                    1,
                    "The rent is",
                )],
                not_found: "The deposit.".into(),
                holds_answer: false,
                ..Reply::default()
            },
        );
        assert_eq!(out["answer"], "searched, not found");
        let shown = text(&out);
        assert!(
            shown.starts_with(
                "Not found by the searches below. The deposit.\n\nThe nearest it read:"
            ),
            "{shown}"
        );
    }

    /// The index keeps a chunk with its document's title on top. Looked for
    /// with the title on, no chunk of a titled document had a place, so no
    /// search by meaning found anything.
    #[test]
    fn a_chunk_kept_under_its_title_is_placed_in_the_text() {
        let body = "Caf\u{e9} lease. The rent is $900. It ends in May.";
        let cut = "The rent is $900.";
        let kept = corpus_index::chunkers::title_headed(Some("lease"), cut);
        assert_eq!(chunk_place(body, Some("lease"), &kept), Some((12, 29)));
        assert_eq!(chunk_place(body, None, cut), Some((12, 29)));
        assert_eq!(chunk_place(body, None, "not there"), None);
        let mut found = vec![Passage {
            doc: 0,
            start: 0,
            end: 14,
            weight: 1.0,
        }];
        add(
            &mut found,
            Passage {
                doc: 0,
                start: 12,
                end: 29,
                weight: 1.0,
            },
        );
        assert_eq!((found.len(), size(&found)), (1, 29));
    }

    #[test]
    fn passages_of_one_place_are_one_and_the_strongest_are_shown() {
        let docs = [doc("a.txt", &"word ".repeat(20_000)), doc("b.txt", "hinge")];
        let at = |start: usize, end: usize, weight: f64| Passage {
            doc: 0,
            start,
            end,
            weight,
        };
        let mut found = Vec::new();
        add(&mut found, at(0, 5_000, 0.1));
        add(&mut found, at(4_900, 7_000, 0.1));
        assert_eq!((found[0].start, found[0].end), (0, 7_000));
        // Too long together: kept apart. Inside one already there: that one.
        add(&mut found, at(6_900, 9_000, 0.1));
        add(&mut found, at(100, 200, 0.1));
        assert_eq!(found.len(), 2);
        // What was found last is shown when it is what the searches point to.
        add(&mut found, at(20_000, 65_000, 0.05));
        assert_eq!(by_word(&docs, "hinge", &mut found), 1);
        let (shown, left) = shown(&docs, &found);
        assert_eq!(left, 1);
        assert!(shown.contains("[1] a.txt") && shown.contains("[4] b.txt\nhinge"));
        assert!(!shown.contains("[3]"));
    }
}
