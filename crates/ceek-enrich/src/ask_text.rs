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
//!    documents, and names what to search for, and which documents to open.
//!    Which bills were paid late is in every bill and statement and in the
//!    words of none, so no search finds it.
//! 2. Code runs those searches and the question itself, by word and (when an
//!    embedder is given) by meaning, and numbers the passages found.
//! 3. The model answers from the passages: each statement with the words of
//!    the passages it rests on, what it did not find, and what else to
//!    search for. While something is missing, or the question asks for every
//!    one of something, steps 2 and 3 run again on the passages not read yet.
//!    Code keeps what each reading gave, and after more than one a last call
//!    writes the answer from those notes. Asked to rewrite its answer at
//!    each reading instead, the model lost six of eight things on the
//!    way (2026-12-21); a thing noted and not in the answer is now said.
//!    The notes are every statement of a reading that held the answer, and
//!    of one that said it did not, each that names a thing for the list or
//!    count (`kept`).
//!    Reading each file by itself for a list or a count was tried and taken
//!    out (2026-12-21): it got one count right that reading many together got
//!    wrong, and lost more than that, since what one file says of another (a
//!    later figure, a correction, a reply) was in neither reading.
//! 4. Code looks for each quoted phrase in the document it is said to be in.
//!    A statement none of whose phrases is there is taken out of the answer
//!    and listed as such. A phrase shortened with "..." stands when each part
//!    is there in order, close together. A phrase that is there gets the
//!    token that cites it, which `check` opens.
//! 5. When the question asks how many, a call before the last settles which
//!    things belong: first what is counted, every condition of the question
//!    in it, then one entry a thing, from the notes and the text around each
//!    quote, with the reason before the verdict, and the entry it is part of
//!    when the question says to count them as one. Code counts those that
//!    belong, are part of no other and whose quote is in a file read, and
//!    the answer is written with that number given. A model that listed
//!    eight wrote "seven" under them, and one that wrote "eight" had a wrong
//!    thing in and a right one out (2026-12-21); a number has no phrase to
//!    quote.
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

/// Times the model reads passages: for one fact, and for every one of
/// something.
const ROUNDS: usize = 4;
const ROUNDS_EVERY: usize = 8;
/// Searches taken from one reply.
const SEARCHES: usize = 8;
/// Passages each search adds.
const PER_SEARCH: usize = 6;
/// Characters of passages the model is shown at once: about 12,000 tokens, so
/// a model with a 32k-token window holds them, the question and its reply.
const PASSAGE_CHARS: usize = 48_000;
/// The same when every one of something is wanted: a long sheet of many
/// documents is read less closely, and one in eleven was misread.
const PASSAGE_CHARS_EVERY: usize = 24_000;
/// Characters of the list of documents shown beside the question.
const LIST_CHARS: usize = 8_000;
/// Characters two overlapping passages may make together and still be shown as
/// one, so a long run of one document cannot take all the room.
const JOINED: usize = 8_000;
/// Documents opened by name.
const OPENED: usize = 30;
/// Passages taken from a named document too long to open whole.
const PER_FILE: usize = 3;
/// Characters either side of a word found.
const AROUND: usize = 400;
const MAX_TOKENS: u32 = 4_000;

const PLAN: &str = "You help a person find something in their own files. You are given their question and \
the names of the files. Reply with what to search the files for. `searches` are short phrases in the words \
the files themselves would use: write the thing asked for in several different ways, and one phrase for each \
part of the question. `words` are exact names, numbers or terms that must appear, each one to three words. \
`files` are files to look in one by one, by the names given, or whole folders by their path (`letters/2024/`), \
which also takes the files in them whose names say nothing: each one of a series (a year of letters, \
all the receipts) when the answer has to be looked for in every one of them, or the few the question itself points \
to. Leave it empty when searching will do. `every` is true when a full answer needs every one of something: a list, a count, or all that changed between \
two papers. `how_many` is true when the question asks for a number of things to be counted, not for an amount \
or a date a paper states. Do not answer the question.";

const ANSWER: &str = "You answer a person's question from passages of their own files, and from nothing else. \
Each passage has a number and says which file it is from.\n\
- Write `statements` that together answer the question, each one or two plain sentences. Put the direct answer first.\n\
- Under each statement give `quotes`: the passage's number and a short phrase copied from it exactly, letter \
for letter, that shows the statement is true. A statement that rests on two files quotes both.\n\
- If the question asks for a list or a count, give every item the passages hold, one statement each. \
`items` names what a statement adds to that list or count, each thing by one short name of its own, the same name every \
time. It is empty for any other statement, and for a thing that turns out not to belong. Do not write the total: it is \
counted for you from the names.\n\
- If there are notes so far, they are from passages you read before. Do not repeat them: write what these passages \
add, or what they show to be wrong in the notes.\n\
- If two passages disagree, or one replaces another, say so and say which is later.\n\
- If the passages do not hold the answer, or only part of it, say in `not_found` what is missing. Do not guess \
and do not use what you know from elsewhere.\n\
- `holds_answer` is true when the statements answer the question, in whole or in part, and false when they only \
say what the passages are about or that the answer is not there.\n\
- If other passages might hold what is missing, or the list may go on, give `search_more`: new phrases to \
search for. Otherwise leave it empty.";

const WRITE: &str = "You write the answer to a person's question from notes taken while reading their own files, and from \
nothing else. Under each note are the numbers of the passages it is from, their files, and words quoted from them.\n\
- Write `statements` that together answer the question, each one or two plain sentences. Put the direct answer first. \
Put notes that say the same thing into one statement.\n\
- Under each statement give `quotes`: the passage number and the quoted words, copied from the notes exactly.\n\
- If the question asks for a list or a count, give every thing the notes hold that belongs to it, one statement each. \
`items` names what a statement adds to that list or count, each thing by one short name, the same thing by the same \
name. Leave out a thing only when the notes show it does not belong. Do not write the total: it is counted for you \
from the names.\n\
- If two notes disagree, or one replaces another, say so and say which is later.\n\
- The person has not seen the notes: speak of their files, never of notes or passages.\n\
- Say in `not_found` what part of the question no note answers; leave it empty when all of it is answered. Do not \
guess and do not use what you know from elsewhere.\n\
- If a count is given with the notes, it is settled: give that number and its things, and no other.\n\
- `holds_answer` is true when the statements answer the question, in whole or in part, and false when they only say \
that the answer is not there.";

const TALLY: &str = "A person asked how many of something there are, and notes were taken while reading their files. You \
settle which things belong to the count. Under each note is the text of the file it is from; where a note and the text \
differ, the text is right.\n\
- First write `counting`: what the question counts, in a few words, with every condition it puts (\"bills paid late in \
2024\", not \"bills\").\n\
- Then write one entry for each different thing the notes speak of that might be counted. The same thing in several notes \
or files is one entry.\n\
- `part_of` names the entry this one is part of, when the question says to count them as one (an attachment, an \
amendment or a second copy of the same thing); it is empty otherwise.\n\
- `name` is a short name for it. `why` says in one or two sentences what the text shows about it, held against exactly \
what the question asks: who does what to whom, when, and any rule the question gives.\n\
- `note` is the number of the note that speaks of it. `passage` and `words` are the passage number and a short phrase \
copied from the text exactly that shows it.\n\
- `belongs` is true only when the thing is what `counting` says, every condition met.";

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
    /// Whether the model has read it, as long as it is now.
    read: bool,
}

#[derive(Deserialize)]
struct Plan {
    #[serde(default)]
    searches: Vec<String>,
    #[serde(default)]
    words: Vec<String>,
    #[serde(default)]
    files: Vec<String>,
    /// The question wants every one of something, so what was found is read
    /// to the end.
    #[serde(default)]
    every: bool,
    #[serde(default)]
    how_many: bool,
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
    /// What it adds to the things the question asks to list or count, by
    /// name. A mark on the statement counted one for "three were late: March,
    /// May and June" (2026-12-21).
    #[serde(default)]
    items: Vec<String>,
}

/// What a question that asks how many might count.
#[derive(Default, Deserialize)]
struct Tally {
    /// What the question counts, every condition in it: a tally that named
    /// only the kind of thing counted every one of that kind, not the few
    /// with the condition the question gave (2026-12-21).
    #[serde(default)]
    counting: String,
    #[serde(default)]
    things: Vec<Thing>,
}

#[derive(Deserialize)]
struct Thing {
    name: String,
    why: String,
    passage: usize,
    words: String,
    /// The entry this is counted with: an attachment and a second
    /// copy were counted as things of their own (2026-12-21).
    #[serde(default)]
    part_of: String,
    /// The note it is from. A thing four readings noted, each with a quote
    /// that is in the file, was not counted when the tally's own copy of the
    /// words was not exact (2026-12-22); the note's quotes stand for it.
    #[serde(default)]
    note: usize,
    belongs: bool,
}

#[derive(Clone, Deserialize)]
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
                "words": { "type": "array", "maxItems": SEARCHES, "items": { "type": "string" } },
                "files": { "type": "array", "maxItems": OPENED, "items": { "type": "string" } },
                "every": { "type": "boolean" },
                "how_many": { "type": "boolean" }
            },
            "required": ["searches", "words", "files", "every", "how_many"]
        }),
    )
    .await?;

    let mut found: Vec<Passage> = Vec::new();
    let mut searched: Vec<Value> = Vec::new();
    let mut unplaced = 0;
    let mut notes: Vec<String> = Vec::new();
    if embedder.is_none() {
        notes.push(
            "The record was searched by word only: no embedding model was given.".to_string(),
        );
    }
    let mut opened_files: Vec<String> = Vec::new();
    let mut in_long: Vec<usize> = Vec::new();
    let (names, over) = with_folders(&docs, &plan.files);
    if over > 0 {
        notes.push(format!(
            "{over} more file(s) the model named, or in folders it named, were not opened: at most {OPENED} are."
        ));
    }
    for name in &names {
        match by_name(&docs, name, &mut found) {
            Some((source, long)) => {
                opened_files.push(source);
                in_long.extend(long);
            }
            None => notes.push(format!(
                "The model asked to open \"{name}\", and no document has that name."
            )),
        }
    }
    if !in_long.is_empty() {
        // The question alone, and each search the plan gave: a clause is found
        // by its own two or three words and not by a question of thirty.
        let mut looks: Vec<(Vec<f32>, &str)> = Vec::new();
        for phrase in std::iter::once(question)
            .chain(plan.searches.iter().map(String::as_str).take(SEARCHES))
            .filter(|p| !p.trim().is_empty())
        {
            let vector = match embedder {
                None => Vec::new(),
                // A failure is said below, where each is searched for in the
                // whole record.
                Some(e) => e
                    .client
                    .embed_one(&as_question(&e.model, phrase))
                    .await
                    .unwrap_or_default(),
            };
            looks.push((vector, phrase));
        }
        for doc in in_long {
            let text = [kernel_types::Sha256Hash::of_str(&docs[doc].text)];
            let mut lists = Vec::new();
            for (vector, phrase) in &looks {
                lists.push(
                    opened
                        .search_in_texts(vector, phrase, PER_FILE, &text)
                        .await
                        .map_err(|e| format!("searching {}: {e}", docs[doc].source))?,
                );
            }
            let best = strongest(lists, |h| h.chunk_id, PER_FILE);
            unplaced += by_chunk(&opened, &docs, &best, &mut found).await?.1;
        }
    }
    let mut asked: HashSet<String> = HashSet::new();
    let mut phrases = vec![question.to_string()];
    phrases.extend(plan.searches.iter().cloned().take(SEARCHES));
    let mut words: Vec<String> = plan.words.iter().cloned().take(SEARCHES).collect();
    let mut readings: Vec<Reply> = Vec::new();
    let mut read_so: Vec<Value> = Vec::new();
    let (rounds, sheet) = match plan.every {
        true => (ROUNDS_EVERY, PASSAGE_CHARS_EVERY),
        false => (ROUNDS, PASSAGE_CHARS),
    };
    for _ in 0..rounds {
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
        if calls > 1 && found.iter().all(|p| p.read) {
            break;
        }
        // Every reading's notes guide the next: a note that points to
        // another file ("use the figure in the other report") answers
        // nothing by itself, and left out of the notes so far, that file was
        // read and its figure not noted (2026-12-22).
        let so_far = match noted(&docs, &found, &readings, true) {
            notes if notes.is_empty() => notes,
            notes => format!("Notes so far:\n{notes}\n"),
        };
        let before: Vec<bool> = found.iter().map(|p| p.read).collect();
        let shown = shown(&docs, &mut found, sheet);
        let these: Vec<usize> = (0..found.len())
            .filter(|&i| found[i].read && !before[i])
            .collect();
        let (mut reply, made) = answered(
            client,
            ANSWER,
            format!("Question: {question}\n\n{so_far}Passages:\n\n{shown}\n\nQuestion: {question}"),
        )
        .await?;
        calls += made;
        read_so.push(reading(&docs, &found, &these, &reply));
        phrases = std::mem::take(&mut reply.search_more);
        phrases.truncate(SEARCHES);
        let answered = reply.holds_answer || readings.iter().any(|r| r.holds_answer);
        let wanting = plan.every || !answered || !reply.not_found.trim().is_empty();
        readings.push(reply);
        if phrases.is_empty() && !(wanting && found.iter().any(|p| !p.read)) {
            break;
        }
    }
    let unread = found.iter().filter(|p| !p.read).count();
    if unread > 0 {
        notes.push(format!(
            "{unread} of the {} passages found were not read: the searches pointed to them least.",
            found.len()
        ));
    }
    if unplaced > 0 {
        notes.push(format!(
            "{unplaced} passage(s) the search returned could not be found in the stored text and were not read."
        ));
    }
    // One reading, or the one that noted anything, is the answer as it
    // stands; so is the last when no reading gave a note to write from. Asked to
    // write from none, the model said no passages were provided, of files
    // it had read 25 passages from.
    let mut from_notes = noted(&docs, &found, &readings, false);
    let noting = readings.iter().filter(|r| kept(r).next().is_some()).count();
    let mut dropped = Vec::new();
    let mut tally = Tally::default();
    let mut notes = 0;
    if plan.how_many && !from_notes.is_empty() {
        calls += 1;
        let shown;
        (shown, notes) = with_text(&docs, &found, &readings);
        tally = ask_model(
            client,
            TALLY,
            format!("Question: {question}\n\nNotes:\n{shown}\n\nQuestion: {question}"),
            "tally",
            tally_schema(),
        )
        .await?;
    }
    let counting = tally.counting.trim().to_string();
    let (count, not_counted) = settled(&docs, &found, tally, notes);
    let as_it_stands = readings.len() == 1 || noting == 1 || from_notes.is_empty();
    let reply = if count.is_empty() && as_it_stands {
        let i = readings
            .iter()
            .position(|r| r.holds_answer && !r.statements.is_empty())
            .or_else(|| readings.iter().position(|r| kept(r).next().is_some()))
            .unwrap_or(readings.len() - 1);
        readings.swap_remove(i)
    } else {
        if !count.is_empty() {
            from_notes.push_str(&format!(
                "\nThe count, settled: {}: {}\n",
                count.len(),
                count.join("; ")
            ));
        }
        let (written, made) = answered(
            client,
            WRITE,
            format!("Question: {question}\n\nNotes:\n{from_notes}\n\nQuestion: {question}"),
        )
        .await?;
        calls += made;
        if count.is_empty() {
            dropped = not_kept(&readings, &written);
        }
        written
    };
    let mut out = held(corpus, &docs, &found, reply);
    out["noted_and_left_out"] = json!(dropped);
    if plan.how_many {
        out["counted"] = json!(count);
        out["not_counted"] = json!(not_counted);
        out["counting"] = json!(counting);
    }
    out["passages"] = found
        .iter()
        .map(|p| json!({ "doc": docs[p.doc].source, "span": [p.start, p.end], "read": p.read }))
        .collect();
    out["readings"] = json!(read_so);
    out["corpus"] = json!(corpus);
    out["question"] = json!(question);
    out["searched"] = json!({
        "documents_in_record": docs.len(), "searches": searched, "opened": opened_files
    });
    out["read_by"] = json!({ "model": model, "calls": calls });
    out["notes"] = json!(notes);
    Ok(out)
}

fn reply_schema() -> Value {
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
                    } },
                    "items": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["text", "quotes", "items"]
            } },
            "not_found": { "type": "string" },
            "holds_answer": { "type": "boolean" },
            "search_more": { "type": "array", "maxItems": SEARCHES, "items": { "type": "string" } }
        },
        "required": ["statements", "not_found", "holds_answer", "search_more"]
    })
}

fn tally_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "counting": { "type": "string" },
            "things": { "type": "array", "items": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "why": { "type": "string" },
                    "note": { "type": "integer" },
                    "passage": { "type": "integer" },
                    "words": { "type": "string" },
                    "part_of": { "type": "string" },
                    "belongs": { "type": "boolean" }
                },
                "required": ["name", "why", "note", "passage", "words", "part_of", "belongs"]
            } }
        },
        "required": ["counting", "things"]
    })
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

/// A reading or the written answer, and the calls it took: asked once more
/// when a statement quotes nothing, since such a statement is taken out. A
/// schema that demanded a quote made llama.cpp's grammar fail at once on
/// some prompts (2026-12-21), so it is asked for in words.
async fn answered(
    client: &DaemonInferenceClient,
    system: &str,
    user: String,
) -> Result<(Reply, u32), String> {
    let reply: Reply = ask_model(client, system, user.clone(), "answer", reply_schema()).await?;
    if reply.statements.iter().all(|s| !s.quotes.is_empty()) {
        return Ok((reply, 1));
    }
    let again = format!(
        "{user}\n\nEvery statement needs at least one quote: a statement with none is taken out of the answer."
    );
    let second: Reply = ask_model(client, system, again, "answer", reply_schema()).await?;
    Ok((second, 2))
}

/// One call whose reply must be JSON of `schema`; a reply that is not is
/// asked for once more. (A second try with the schema in the prompt and no
/// grammar ran to the token limit twice, 2026-12-21: llama.cpp's grammar
/// failure is met in the client, `whole_before`.)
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
        let reply = match client.complete(&prompt).await {
            Ok(reply) => reply,
            Err(e) => {
                why = e.to_string();
                continue;
            }
        };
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
        "no reply in the JSON asked for, in two tries (the last: {why})"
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
            let mut folders: BTreeMap<&str, usize> = BTreeMap::new();
            for d in &names[i..] {
                *folders.entry(folder(&d.source)).or_default() += 1;
            }
            out.push_str(&format!("(and {} more:", names.len() - i));
            for (f, n) in folders.iter().take(OPENED) {
                out.push_str(&format!(" {n} in {f}"));
            }
            out.push_str(")\n");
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
            p.read &= new.start >= p.start && new.end <= p.end;
            p.start = p.start.min(new.start);
            p.end = p.end.max(new.end);
            p.weight += new.weight;
        }
        None => found.push(new),
    }
}

/// The folder a document's file is in, with its `/`; a mailbox's messages are
/// in the folder the mailbox is in.
fn folder(source: &str) -> &str {
    let file = source.split('#').next().unwrap_or(source);
    file.rfind('/').map_or("./", |i| &file[..=i])
}

/// The names to open, a folder's name replaced by the files in it and in the
/// folders inside it, each once and at most [`OPENED`]; and how many more
/// there were.
fn with_folders(docs: &[Doc], files: &[String]) -> (Vec<String>, usize) {
    let mut seen = HashSet::new();
    let mut names: Vec<String> = Vec::new();
    for name in files {
        let name = name.trim();
        let path = format!("{}/", name.trim_start_matches("./").trim_end_matches('/'));
        let named = docs.iter().any(|d| d.source == name || heading(d) == name);
        let inside: Vec<&str> = match named || path == "/" {
            true => Vec::new(),
            false => docs
                .iter()
                .map(|d| d.source.as_str())
                .filter(|s| s.starts_with(&path))
                .collect(),
        };
        let these = match inside.is_empty() {
            true => vec![name],
            false => inside,
        };
        names.extend(
            these
                .into_iter()
                .filter(|n| seen.insert(n.to_string()))
                .map(str::to_string),
        );
    }
    let over = names.len().saturating_sub(OPENED);
    names.truncate(OPENED);
    (names, over)
}

/// Add the document `name` names, each of its parts: whole when it is at most
/// [`JOINED`] characters. The document's name, and the parts that are longer,
/// for the question to be looked for in each: the start of twenty long
/// documents held none of the clauses asked about and left no room for them. The model
/// may copy the title or date shown beside the name.
fn by_name(docs: &[Doc], name: &str, found: &mut Vec<Passage>) -> Option<(String, Vec<usize>)> {
    let name = name.trim();
    let d = docs
        .iter()
        .find(|d| d.source == name || heading(d) == name)?;
    let source = d.source.clone();
    let mut long = Vec::new();
    for (doc, d) in docs.iter().enumerate().filter(|(_, d)| d.source == source) {
        let end = d.text.chars().count();
        if end > JOINED {
            long.push(doc);
            continue;
        }
        add(
            found,
            Passage {
                doc,
                start: 0,
                end,
                weight: 1.0,
                read: false,
            },
        );
    }
    Some((source, long))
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
                read: false,
            },
        );
    }
    first.len()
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
                read: false,
            },
        );
    }
    Ok((from.len(), lost))
}

/// The passages not read yet as the model reads them, each under its number
/// from 1: those the searches point to most strongly, up to `sheet`
/// characters, each document's together and in its order. They are marked as
/// read.
fn shown(docs: &[Doc], found: &mut [Passage], sheet: usize) -> String {
    let mut order: Vec<usize> = (0..found.len()).filter(|&i| !found[i].read).collect();
    order.sort_by(|a, b| found[*b].weight.total_cmp(&found[*a].weight));
    let mut used = 0;
    let mut fits: Vec<usize> = Vec::new();
    for i in order {
        let long = found[i].end - found[i].start;
        if used + long <= sheet || used == 0 {
            used += long;
            fits.push(i);
        }
    }
    fits.sort_unstable_by_key(|&i| (found[i].doc, found[i].start));
    for &i in &fits {
        found[i].read = true;
    }
    numbered(docs, found, &fits)
}

/// What one reading was of and what it gave, for a person to see where a
/// thing was missed: not found, not noted, or left out of the answer.
fn reading(docs: &[Doc], found: &[Passage], these: &[usize], reply: &Reply) -> Value {
    let mut files: Vec<&str> = these
        .iter()
        .map(|&i| docs[found[i].doc].source.as_str())
        .collect();
    files.dedup();
    let statements: Vec<&str> = reply.statements.iter().map(|s| s.text.as_str()).collect();
    json!({ "files": files, "statements": statements, "holds_answer": reply.holds_answer })
}

/// These passages, each under its number from 1.
fn numbered(docs: &[Doc], found: &[Passage], these: &[usize]) -> String {
    let mut out = String::new();
    for &i in these {
        let p = &found[i];
        let d = &docs[p.doc];
        let text: String = d.text.chars().skip(p.start).take(p.end - p.start).collect();
        out.push_str(&format!("[{}] {}\n{text}\n\n", i + 1, heading(d)));
    }
    out
}

/// The statements of a reading that go to the notes: all of one that held
/// the answer, and of one that said it did not, those that name a thing for
/// the list or count. A reading that noted the one thing it found said it
/// did not hold the answer, as the count was not whole, and that thing was
/// not counted; taking every statement of such readings took "the passages
/// hold no notice of that kind" too, and the things the notices gave were
/// then not counted (2026-12-21).
fn kept(r: &Reply) -> impl Iterator<Item = &Statement> {
    r.statements
        .iter()
        .filter(move |s| r.holds_answer || !s.items.is_empty())
}

/// What the readings gave, as notes: each statement with those of its quotes
/// that are in their files: of every reading when `every`, else as
/// [`kept`].
fn noted(docs: &[Doc], found: &[Passage], readings: &[Reply], every: bool) -> String {
    let mut out = String::new();
    for s in readings.iter().flat_map(|r| {
        r.statements
            .iter()
            .filter(move |s| every || r.holds_answer || !s.items.is_empty())
    }) {
        let stand: Vec<(&Quote, &Passage)> = s
            .quotes
            .iter()
            .filter_map(|q| Some((q, quoted(docs, found, q)?.0)))
            .collect();
        if stand.is_empty() {
            continue;
        }
        out.push_str(&format!("- {}\n", s.text));
        if !s.items.is_empty() {
            out.push_str(&format!("  items: {}\n", s.items.join("; ")));
        }
        for (q, p) in stand {
            out.push_str(&format!(
                "  [{}] {}: \"{}\"\n",
                q.passage,
                heading(&docs[p.doc]),
                q.words
            ));
        }
    }
    out
}

/// The things named in the readings that held the answer and not in what was
/// written from them, each once.
fn not_kept(readings: &[Reply], written: &Reply) -> Vec<String> {
    let mut seen: HashSet<String> = written
        .statements
        .iter()
        .flat_map(|s| &s.items)
        .map(|n| n.trim().to_lowercase())
        .collect();
    readings
        .iter()
        .filter(|r| r.holds_answer)
        .flat_map(|r| &r.statements)
        .flat_map(|s| &s.items)
        .filter(|n| seen.insert(n.trim().to_lowercase()))
        .cloned()
        .collect()
}

/// The passage a quote names, and where its words stand in that document.
fn quoted<'a>(
    docs: &[Doc],
    found: &'a [Passage],
    q: &Quote,
) -> Option<(&'a Passage, (usize, usize))> {
    let p = found.get(q.passage.checked_sub(1)?)?;
    Some((p, place(&docs[p.doc].text, &q.words, p.start)?))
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
            match quoted(docs, found, q) {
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
            let mut row = json!({ "text": s.text, "items": s.items, "cites": cites });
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

/// The names that belong and whose words are in their file, each once, and
/// what was looked at and is not in the count, with why.
fn settled(
    docs: &[Doc],
    found: &[Passage],
    tally: Tally,
    notes: usize,
) -> (Vec<String>, Vec<Value>) {
    let mut seen = HashSet::new();
    let mut count = Vec::new();
    let mut not = Vec::new();
    let names: HashSet<String> = tally
        .things
        .iter()
        .map(|t| t.name.trim().to_lowercase())
        .collect();
    for t in tally.things {
        let name = t.name.trim().to_string();
        let of = t.part_of.trim();
        if !of.is_empty()
            && of.to_lowercase() != name.to_lowercase()
            && names.contains(&of.to_lowercase())
        {
            not.push(json!({ "name": name, "why": format!("counted as part of {of}") }));
            continue;
        }
        let q = Quote {
            passage: t.passage,
            words: t.words,
        };
        let why = if !t.belongs {
            t.why
        } else if quoted(docs, found, &q).is_none()
            && !in_a_file_read(docs, found, &q.words)
            && !(1..=notes).contains(&t.note)
        {
            format!(
                "the words quoted for it, \"{}\", are in no file read, and it names no note",
                q.words
            )
        } else {
            if !name.is_empty() && seen.insert(name.to_lowercase()) {
                count.push(name);
            }
            continue;
        };
        not.push(json!({ "name": name, "why": why }));
    }
    (count, not)
}

/// Whether `words` are in any document a passage was read from. A tally
/// quotes the text around a note's quote, which can be past its passage or
/// under another note's number: a thing sent with a covering note was quoted
/// from the note and not counted (2026-12-21).
fn in_a_file_read(docs: &[Doc], found: &[Passage], words: &str) -> bool {
    let mut seen = HashSet::new();
    found
        .iter()
        .filter(|p| p.read && seen.insert(p.doc))
        .any(|p| place(&docs[p.doc].text, words, 0).is_some())
}

/// The notes of the readings, each with the text of the
/// file around its quotes, up to one sheet: a note can have a thing the wrong
/// way round ("may inspect its books": whose?), and the text settles it.
/// Each note shown is numbered from 1, and only one with a quote in its file
/// is shown; the second value is how many are.
fn with_text(docs: &[Doc], found: &[Passage], readings: &[Reply]) -> (String, usize) {
    let mut out = String::new();
    let mut n = 0;
    for s in readings.iter().flat_map(kept) {
        let mut note = format!("- (note {}) {}\n", n + 1, s.text);
        let mut any = false;
        for q in &s.quotes {
            let Some((p, (start, end))) = quoted(docs, found, q) else {
                continue;
            };
            any = true;
            let d = &docs[p.doc];
            let from = start.saturating_sub(AROUND);
            let around: String = d
                .text
                .chars()
                .skip(from)
                .take(end + AROUND - from)
                .collect();
            note.push_str(&format!(
                "  [{}] {}: ... {} ...\n",
                q.passage,
                heading(d),
                around.split_whitespace().collect::<Vec<_>>().join(" ")
            ));
        }
        if any && out.chars().count() + note.chars().count() <= PASSAGE_CHARS {
            out.push_str(&note);
            n += 1;
        }
    }
    (out, n)
}

/// The `n` things several searches point to most strongly: each search gives
/// one for its first and less for each after it, added up.
fn strongest<T, K: std::hash::Hash + Eq>(
    lists: Vec<Vec<T>>,
    key: impl Fn(&T) -> K,
    n: usize,
) -> Vec<T> {
    let mut at: std::collections::HashMap<K, usize> = std::collections::HashMap::new();
    let mut all: Vec<(f64, T)> = Vec::new();
    for list in lists {
        for (rank, thing) in list.into_iter().enumerate() {
            let weight = 1.0 / (rank + 1) as f64;
            match at.get(&key(&thing)) {
                Some(&i) => all[i].0 += weight,
                None => {
                    at.insert(key(&thing), all.len());
                    all.push((weight, thing));
                }
            }
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.into_iter().take(n).map(|(_, t)| t).collect()
}

/// Where `quote` stands in `text`, in characters: the place at or after
/// `near` first, else anywhere. White space, letter case and the shape of
/// quotation marks and dashes are not compared, since a model copying a
/// phrase across a line break or out of a PDF changes them; every letter and
/// figure is. Where the file has U+FFFD, a PDF whose font does not say which
/// letters a glyph is (often "ti"), up to three characters of the quote may
/// stand: the model writes the word it takes it for.
fn place_one(text: &str, quote: &str, near: usize) -> Option<(usize, usize)> {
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
    for i in 0..have.len() {
        if have[i].1 == want[0]
            && let Some(n) = runs(&have[i..], &want)
        {
            let at = (have[i].0, have[i + n - 1].0 + 1);
            if at.0 >= near {
                return Some(at);
            }
            first.get_or_insert(at);
        }
    }
    first
}

/// Where `quote` stands in `text` (see [`place_one`]), a quote shortened
/// with "..." too: each part in order, each within [`GAP`] characters of the
/// one before. A notice quoted from its first line to the name it gave,
/// with "..." between, was taken for words not in the file (2026-12-21).
fn place(text: &str, quote: &str, near: usize) -> Option<(usize, usize)> {
    let parts: Vec<&str> = quote
        .split(['\u{2026}'])
        .flat_map(|p| p.split("..."))
        .filter(|p| p.chars().filter(|c| c.is_alphanumeric()).count() >= 3)
        .collect();
    let (first, rest) = parts.split_first()?;
    let (start, mut end) = place_one(text, first, near)?;
    for part in rest {
        let (at, to) = place_one(text, part, end)?;
        if at < end || at - end > GAP {
            return None;
        }
        end = to;
    }
    Some((start, end))
}

/// How many characters of `have` spell `want` from its start, or `None`.
fn runs(have: &[(usize, char)], want: &[char]) -> Option<usize> {
    let mut n = 0;
    while n < want.len() {
        match have.get(n)?.1 {
            '\u{fffd}' => {
                let rest = &have[n + 1..];
                return (0..=3.min(want.len() - n))
                    .find_map(|k| runs(rest, &want[n + k..]))
                    .map(|m| n + 1 + m);
            }
            c if c == want[n] => n += 1,
            _ => return None,
        }
    }
    Some(n)
}

/// The most characters left out where a quote says "...".
const GAP: usize = 1_500;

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
    let counted: Vec<String> = list(&out["counted"]).iter().map(s).collect();
    if out["answer"] == "read" && !counted.is_empty() {
        let what = match s(&out["counting"]) {
            w if w.is_empty() => String::new(),
            w => format!(" ({w})"),
        };
        t.push_str(&format!(
            "{}{what}, counted from what was read: {}\n\n",
            counted.len(),
            counted.join("; ")
        ));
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
        let why = match list(&gone["quotes_not_in_the_file"]).is_empty() {
            true => "it quoted nothing",
            false => "the words it quoted are not in the file",
        };
        t.push_str(&format!(
            "Taken out, because {why}: {}\n\n",
            s(&gone["text"])
        ));
    }
    let dropped: Vec<String> = list(&out["noted_and_left_out"]).iter().map(s).collect();
    if !dropped.is_empty() {
        t.push_str(&format!(
            "Noted while reading, and not in the answer under that name: {}\n\n",
            dropped.join("; ")
        ));
    }
    for not in list(&out["not_counted"]) {
        t.push_str(&format!(
            "Looked at and not counted: {}: {}\n\n",
            s(&not["name"]),
            s(&not["why"])
        ));
    }
    let searches: Vec<String> = list(&out["searched"]["searches"])
        .iter()
        .map(|q| format!("\"{}\"", s(&q["for"])))
        .collect();
    let files: Vec<String> = list(&out["searched"]["opened"]).iter().map(s).collect();
    let opened = match files.is_empty() {
        true => String::new(),
        false => format!(", and by opening {}", files.join(", ")),
    };
    t.push_str(&format!(
        "Read by {} from passages of {} documents, found by searching for {}{opened}. Each quote was found in its \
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
            items: Vec::new(),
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
            read: false,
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
            read: false,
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
            read: false,
        }];
        add(
            &mut found,
            Passage {
                doc: 0,
                start: 12,
                end: 29,
                weight: 1.0,
                read: false,
            },
        );
        assert_eq!((found.len(), found[0].start, found[0].end), (1, 0, 29));
    }

    #[test]
    fn passages_of_one_place_are_one_and_the_strongest_are_shown() {
        let docs = [doc("a.txt", &"word ".repeat(20_000)), doc("b.txt", "hinge")];
        let at = |start: usize, end: usize, weight: f64| Passage {
            doc: 0,
            start,
            end,
            weight,
            read: false,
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
        let first = shown(&docs, &mut found, PASSAGE_CHARS);
        assert!(first.contains("[1] a.txt") && first.contains("[4] b.txt\nhinge"));
        assert!(!first.contains("[3]") && !found[2].read);
        // The next reading is of what is left, and of a passage that grew.
        add(&mut found, at(8_900, 9_500, 0.1));
        let next = shown(&docs, &mut found, PASSAGE_CHARS);
        assert!(next.contains("[2]") && next.contains("[3]") && !next.contains("[1]"));
        assert!(found.iter().all(|p| p.read) && shown(&docs, &mut found, PASSAGE_CHARS).is_empty());
    }

    /// Each file of a series has to be looked in, and none names the answer.
    #[test]
    fn a_file_the_model_names_is_opened_whole_or_left_to_be_searched() {
        let docs = [
            doc("letters/may.pdf", "Present: Ann, Bo."),
            doc("letters/june.pdf", &"Present: Bo. ".repeat(1_000)),
        ];
        let mut found = Vec::new();
        let named = by_name(&docs, " letters/may.pdf", &mut found);
        assert_eq!(named, Some(("letters/may.pdf".into(), vec![])));
        assert_eq!((found[0].doc, found[0].start, found[0].end), (0, 0, 17));
        let named = by_name(&docs, "letters/june.pdf", &mut found);
        assert_eq!(named, Some(("letters/june.pdf".into(), vec![1])));
        assert_eq!(by_name(&docs, "letters/july.pdf", &mut found), None);
        assert_eq!(found.len(), 1);
    }

    /// Two statements were saved as web pages named for the site they are
    /// from, so no name said to open them.
    #[test]
    fn a_folder_the_model_names_is_the_files_in_it() {
        let mut docs = vec![
            doc("letters/may.pdf", "May."),
            doc("letters/2025/june.pdf", "June."),
            doc("letters-old/x.pdf", "Old."),
            doc("letter.txt", "Hello."),
        ];
        let files = [
            "letters/".to_string(),
            "letters/may.pdf".into(),
            "no".into(),
        ];
        let (names, over) = with_folders(&docs, &files);
        assert_eq!(names, ["letters/may.pdf", "letters/2025/june.pdf", "no"]);
        assert_eq!(over, 0);
        docs.extend((0..OPENED).map(|i| doc(&format!("many/{i}.txt"), "One.")));
        let (names, over) = with_folders(&docs, &["letter.txt".into(), "many".into()]);
        assert_eq!((names.len(), over), (OPENED, 1));
        assert_eq!(folder("mail/in.mbox#a/b"), "mail/");
        assert_eq!(folder("letter.txt"), "./");
    }

    /// A PDF's "ti" came out as U+FFFD, the model quoted the word it took it
    /// for, and a true statement was taken out.
    #[test]
    fn a_quote_is_found_across_letters_the_file_does_not_name() {
        let text = "look into ren\u{fffd}ng a small van";
        assert_eq!(place(text, "into renting a small", 0), Some((5, 24)));
        assert_eq!(place(text, "into ren\u{162}ng a small", 0), Some((5, 24)));
        assert_eq!(place(text, "into rending a van", 0), None);
        let notice = "There are 5 employees transferring. Employee name: Ada Lunde. Done.";
        assert_eq!(
            place(notice, "There are 5 ... Employee name: Ada Lunde", 0),
            Some((0, 60))
        );
        assert_eq!(
            place(notice, "There are 5\u{2026}Ada Lunde", 0),
            Some((0, 60))
        );
        assert_eq!(place(notice, "Employee name ... There are 5", 0), None);
        assert_eq!(place("rent is 900", "rent is 950", 0), None);
    }

    /// The notes hold the quotes that stand, a thing noted and not written is
    /// known, and a number is what code counts of the things that belong and
    /// are quoted, not what the model writes.
    #[test]
    fn the_notes_keep_only_what_is_quoted_and_the_count_is_counted() {
        let docs = [doc("checks.txt", "Check 1: $10. Check 2: $20.")];
        let found = [Passage {
            doc: 0,
            start: 0,
            end: 28,
            weight: 1.0,
            read: true,
        }];
        let item = |t: &str, w: &str| Statement {
            items: vec![w.split(':').next().unwrap_or_default().to_string()],
            ..said(t, 1, w)
        };
        let reply = Reply {
            statements: vec![
                item("One of $10.", "Check 1: $10"),
                item("One of $20.", "Check 2: $20"),
                item("One of $30.", "Check 3: $30"),
                Statement {
                    items: vec!["check 1".into(), "Check 2".into()],
                    ..said("Two in all.", 1, "Check 1: $10. Check 2")
                },
            ],
            holds_answer: true,
            ..Reply::default()
        };
        // A reading that says it does not hold the answer still noted a
        // thing that belongs to it, and what it says is missing is no note.
        let part = Reply {
            statements: vec![
                item("A check of $20.", "Check 2: $20"),
                said("No check of $40 is here.", 1, "Check 1"),
            ],
            ..Reply::default()
        };
        let readings = [part, reply];
        let carried = noted(&docs, &found, &readings, false);
        assert!(noted(&docs, &found, &readings, true).contains("No check of $40"));
        assert!(
            carried.contains("- One of $10.\n  items: Check 1\n  [1] checks.txt: \"Check 1: $10\""),
            "{carried}"
        );
        assert!(carried.starts_with("- A check of $20.\n"), "{carried}");
        assert!(!carried.contains("$40"), "{carried}");
        let written = Reply {
            statements: vec![item("One of $10.", "check 1: $10")],
            ..Reply::default()
        };
        assert_eq!(not_kept(&readings, &written), ["Check 2", "Check 3"]);
        let [_, reply] = readings;
        assert!(!carried.contains("$30"), "{carried}");
        let (around, shown_notes) = with_text(&docs, &found, std::slice::from_ref(&reply));
        assert_eq!(shown_notes, 3, "{around}");
        assert!(
            around.contains(
                "- (note 1) One of $10.\n  [1] checks.txt: ... Check 1: $10. Check 2: $20. ...\n"
            ),
            "{around}"
        );
        assert!(!around.contains("$30"), "{around}");
        let thing = |name: &str, words: &str, belongs| Thing {
            name: name.into(),
            why: "It was not paid.".into(),
            passage: 1,
            words: words.into(),
            part_of: String::new(),
            note: 0,
            belongs,
        };
        // Its own words are not in the file, and the note it names stands.
        let (by_note, _) = settled(
            &docs,
            &found,
            Tally {
                counting: "checks".into(),
                things: vec![Thing {
                    note: 1,
                    ..thing("Check 1", "Check enclosed $10", true)
                }],
            },
            1,
        );
        assert_eq!(by_note, ["Check 1"]);
        let (count, not) = settled(
            &docs,
            &found,
            Tally {
                counting: "checks not paid".into(),
                things: vec![
                    thing("Check 1", "Check 1: $10", true),
                    thing("check 1", "Check 1: $10", true),
                    thing("Check 2", "Check 2: $20", true),
                    thing("Check 3", "Check 3: $30", true),
                    thing("Check 4", "Check 1", false),
                    Thing {
                        part_of: "Check 2".into(),
                        ..thing("Check 2's stub", "Check 2: $20", true)
                    },
                ],
            },
            1,
        );
        let mut out = held("home", &docs, &found, reply);
        out["counted"] = json!(count);
        out["not_counted"] = json!(not);
        let shown = text(&out);
        assert!(
            shown.starts_with("2, counted from what was read: Check 1; Check 2\n"),
            "{shown}"
        );
        assert!(shown.contains("One of $20.") && shown.contains("Taken out"));
        for why in [
            "not counted: Check 3: the words quoted for it, \"Check 3: $30\", are in no file read, and it names no note\n",
            "not counted: Check 4: It was not paid.\n",
            "not counted: Check 2's stub: counted as part of Check 2\n",
        ] {
            assert!(shown.contains(why), "{shown}");
        }
    }

    /// The clause was third for the question and first for the clause's own words.
    #[test]
    fn the_passage_several_searches_point_to_comes_first() {
        let lists = vec![vec!["a", "b", "c"], vec!["c", "d"], vec!["c", "a"]];
        assert_eq!(strongest(lists, |t| *t, 2), ["c", "a"]);
        assert!(strongest(Vec::<Vec<&str>>::new(), |t| *t, 2).is_empty());
    }
}
