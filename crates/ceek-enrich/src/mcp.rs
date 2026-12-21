// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek-enrich mcp`: the evidence engine's one door (docs/UI_LAYER_SPEC.md,
//! opened by the operator on 2026-12-03). It serves the engine's own verbs as
//! MCP tools, the same for every installed graph, so any MCP host (Open WebUI,
//! Claude, an IDE) reaches every record one way and nothing is installed into
//! the host.
//!
//! Each tool is a verb this binary already runs, through the same function
//! the CLI prints from, so a door answer is the CLI's answer:
//!
//! | tool      | verb                                   |
//! |-----------|----------------------------------------|
//! | `corpora` | what is held (indexes dir, recipe)     |
//! | `grammar` | `ontology grammar --json`              |
//! | `ask`     | `ontology query --json [--snapshot]`; with `keep`, `keep` |
//! | `check`   | `answer` then `verify` against the index |
//! | `changed` | `invalidated <from> <current>`; with no `from`, `kept changed` (and `kept seen` with `mark_seen`) |
//! | `research`| `research` (the `dr` binary; a task to poll) |
//!
//! The protocol is the upstream dispatcher (`host_kit::mcp`, ported); this
//! file is only the tool host. It answers over Streamable HTTP on loopback
//! (`--listen`, default 127.0.0.1:8790, path `/mcp`) or over stdio
//! (`--stdio`); off this machine, or from a container, a request needs the
//! token in `--token-file` (`door_access.rs`). `--corpus <id>` (repeatable,
//! or comma-separated) limits what the door serves; with none it serves
//! every index under the data root.
//!
//! `ask` and `check` name the receipt (`receipt.html`, MCP Apps'
//! `_meta.ui.resourceUri`), which a host that renders apps shows inline with
//! the result; the same page is at `GET /receipt` for a host that does not.
//!
//! The engine makes no model call here: every tool answers from the store,
//! but for the query writer (`--query-model`) and `research`, which runs the
//! deep-research system with `--research-model` (src/research.rs).

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use corpus_engine::atlas_traversal::typed::TypedQuery;
use host_kit::mcp::{
    McpDispatcher, McpRequestContext, McpRequestHandler, McpToolHost, ToolOutcome, dispatch_body,
};
use oicp_types::jsonrpc::{JsonRpcRequest, JsonRpcResponse};
use serde_json::{Value, json};
use sovereign_enrichment_catalog::paths;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

use crate::receipts::Receipts;

const USAGE: &str = "usage: ceek-enrich mcp [--listen <addr:port> [--token-file <path>] | --stdio] [--corpus <id>[,<id>]]... [--result-budget <tokens>] [--name-match exact|loose] \
[--query-model <model> --query-base-url <url> [--query-consent personal|peer|public-web]] \
[--research-model <model> --research-base-url <url> [--research-embed-base-url <url>]] \
[--embed-model <model> --embed-base-url <url>] [--notebook <file>]... [--models <file>]\n  the query and research models are the flags, else [query] and [research] in the config file";
/// The query writer's output cap and attempts: upstream's planner
/// (`atom_enum_typed.rs@4b029d3d0`, QUERY_MAX_TOKENS and its one retry).
const QUERY_MAX_TOKENS: u32 = 400;
const QUERY_ATTEMPTS: u32 = 2;
const DEFAULT_LISTEN: &str = "127.0.0.1:8790";
/// The receipt (docs/UI_LAYER_SPEC.md §3): one self-contained page, the same
/// bytes inline in an MCP Apps host and at `GET /receipt`.
const RECEIPT_HTML: &str = include_str!("receipt.html");
const RECEIPT_URI: &str = "ui://ceek-enrich/receipt";
/// MCP Apps (2026-01-26): the resource type a host renders as an app.
const RECEIPT_MIME: &str = "text/html;profile=mcp-app";
/// How many corpora one `corpora` answer lists before it says how many more
/// there are: a data root can hold thousands of indexes, and a model's
/// context is not the place for all of them. The rest are named as a count,
/// never dropped silently (AGENTS rule 8).
const LIST_LIMIT: usize = 100;

const INSTRUCTIONS: &str = "\
This server is an evidence engine over records held on this computer. Every fact it returns is a claim \
pinned to the exact words of a document, and it declines when the record does not say.

To answer a question about a record:
1. Call `corpora` to find the record (pass `match` to narrow the list).
2. Call `grammar` with that corpus to learn the kinds of things it holds and how to write a typed query.
3. Write a typed query and call `ask`. Its answer word is one of: `stated` (the rows are what the record \
says), `derived` (the rows rest on statements a rule derived, not on words a document states), \
`searched, not found` (the record was searched and does not state it), `not searched` (the record was not \
searched for this). A refusal (`query_invalid`) names what is wrong with the query: fix it, or tell the \
person what cannot be asked.
4. Begin your reply with the receipt the `ask` result's text carries, unchanged and whole, its link included: \
the person may see nothing of the result but what you write. Then answer only from the rows. Put each row's \
`[cite:...]` token right after the sentence it supports. Never state a fact no row gives; if the answer is \
`searched, not found`, say the record does not state it and what was searched.
5. Call `check` with the corpus, the question and your answer: it shows each sentence beside the words it \
cites, and which sentences are not held. Show the person that result.

When the person asks to keep or follow a question, call `ask` with `keep: true`: the engine runs it again after \
every update of the record. `corpora` says how many saved answers changed; `changed` with only the corpus shows \
each with its answer before and now. Pass `mark_seen: true` only once you have shown them to the person.

For an open question no typed query can express, `research` (when this door has a research model) works it \
through the deep-research system. It runs for minutes: start it with `corpus` and `question`, then call it with the \
`task` it returns until the result comes. The result is research grade, a different grade from the four answer \
words: only its quotes are checked against the record. Tell the person so, and keep its [cite:...] tokens and \
its UNALIGNED marks when you pass it on.

To gather from the record's own documents, with no model in the way: `documents` with `describe: true` lists \
the fields its documents carry and their commonest values. Then `documents` filters by those fields (`where`) \
and by exact words in the text (`text_any`, `text_all`, `text_none`, and `text_groups` for any of these AND any \
of those; a trailing * matches any ending), and counts (`count_only`), groups (`group_by`) or lists what it keeps, \
with the passages around each match. `join` sets what it keeps beside other documents sharing a field (a member's \
speeches beside the same member's trades) in one call. `read` opens a document's text. Use them when a question is \
a filter, count or join over the documents' fields, or asks what someone wrote or said about something: narrow by \
the fields, match the words (try the other names and spellings a thing goes by), read the passages, and judge them \
yourself with the question in hand. Match a text by what it is about (the thing's names, its products, its people, \
its other spellings). Words of the attitude the question asks about (oppose, against, words of blame) find some of \
its statements quickly, but never all (\"coverage that simply does not exist\" criticizes insurers with no word \
of blame): use them to find the first ones, never as the whole search; cover the rest by what the texts are about, \
and read the passages to judge the attitude. To pair what people said with what they hold or did (speeches beside trades), take \
one topic at a time: `group_by` the other side's field to see its values, then `documents` on the topic's words with \
a `join` on the person whose other side keeps only the values that topic covers (an industry's names beside the \
industries that are it), and judge each passage. Work it as research: list what the question needs, gather each \
part, and name what you looked for and did not find. When the question asks which ones, give every one (a compact \
list, paging `group_by` with `offset` until none are left), not a sample. When it spans every value of a field \
(any industry, any member), cover them all: `group_by` the field (or a coarser one, as sector over industry), then \
one search or join per value or family of values, and say which you covered. Every result says what it searched; a match of none is `searched, not found` \
over that scope. Each passage carries a `[cite:...]` token: put it after the sentence that quotes the passage, with \
the quoted words in double quotes, and `check` holds each quote against the passage it cites. Never write what \
`check` said into the answer: the person reads its result beside the answer, and a draft checked is not the answer \
sent.";

/// The tool host: what this door serves. Cheap to clone, so the turn face
/// (`turns.rs`) answers through the same host the MCP dispatcher holds.
#[derive(Clone)]
pub(crate) struct Door {
    /// `--corpus`: the only corpora served. `None` is every index.
    only: Option<Vec<String>>,
    /// `--query-model`: the model the engine writes a typed query with when a
    /// host's model sends a question and no query. `None` is no writer, and an
    /// `ask` without a query is refused, named, never answered another way.
    writer: Option<Arc<QueryWriter>>,
    /// `--result-budget`: the tokens an `ask` result is fitted to when the
    /// call gives no `budget` of its own (`fit.rs`).
    result_budget: u64,
    /// `--name-match`: how a query's names meet the records' (`loose`, the
    /// default, reads a name no record carries exactly as the one record it
    /// can only mean, and says so).
    name_match: understanding_atlas::atlas_traversal::typed::NameMatch,
    /// Where this door keeps the receipts it hands out (`receipts.rs`), each
    /// at its own link when it serves HTTP and named by its file over stdio,
    /// where there is no page. Kept either way, so the map (map.rs) draws
    /// the answers a chat app checked through a stdio door too. `None` only
    /// for a door made in tests and by `ask`.
    receipts: Option<Arc<Receipts>>,
    /// `--research-model`/`--research-base-url`: the deep-research runs this
    /// door has started, and what each is run with. `None` is no research
    /// model, and `research` is refused, named.
    research: Option<(Arc<crate::research::Tasks>, crate::research::Settings)>,
    /// `--embed-model`/`--embed-base-url`: a query name no record carries is
    /// read by meaning, and the answer says so (`meaning.rs`). `None` is no
    /// such reading: the name stays unmatched, as its note says.
    meaning: Option<Arc<crate::meaning::Embedder>>,
    /// `--notebook`: the notebook files whose questions the map (`map.rs`)
    /// draws as matters. Empty is a map with no matters on it.
    notebook: Vec<std::path::PathBuf>,
}

/// The door's default result budget, in tokens, for a caller that names none:
/// room for a result beside a chat model's system prompt, tool list and a few
/// turns in a 32k context. A caller with more room or less says so with
/// `budget`; a turn says so with `max_tokens`.
const DEFAULT_RESULT_BUDGET: u64 = 4000;

/// Keep `out` as a receipt when this door keeps them, and put its link on it;
/// when it cannot be kept, say so in the answer's notes (rule 8), never drop
/// the link silently.
fn keep_receipt(receipts: Option<&Receipts>, tool: &str, corpus: &str, out: &mut Value) {
    let Some(r) = receipts else { return };
    match r.keep(tool, corpus, out) {
        // A stdio door's receipt has no page: it is named as a file, so no
        // reply offers a link that opens nothing.
        Ok(url) if r.links() => out["receipt_url"] = json!(url),
        Ok(file) => out["receipt_file"] = json!(file),
        Err(why) => {
            let note = json!(format!("this answer's receipt could not be kept: {why}"));
            match out["notes"].as_array_mut() {
                Some(notes) => notes.push(note),
                None => out["notes"] = json!([note]),
            }
        }
    }
}

/// `GET /receipt/{id}`: the receipt page with its answer in it, read from the
/// receipt kept on disk, so a link outlives the door that made it.
async fn receipt_page(
    axum::extract::State(door): axum::extract::State<Door>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let kept = door.receipts.clone();
    let found = tokio::task::spawn_blocking(move || kept.as_ref().and_then(|r| r.get(&id)))
        .await
        .ok()
        .flatten();
    let Some(result) = found else {
        return (
            axum::http::StatusCode::NOT_FOUND,
            axum::response::Html(
                "<!DOCTYPE html><meta charset=utf-8><title>Receipt</title><p>No receipt is kept here by this \
                 link: it was not made on this computer, or its file under the data root's <code>receipts/</code> \
                 was removed. Ask again for a new one.</p>",
            ),
        )
            .into_response();
    };
    // `<` escaped as <: still the same JSON, and nothing in it can close
    // the script element it sits in.
    let data = result.to_string().replace('<', "\\u003c");
    let page = RECEIPT_HTML.replacen(
        "<script>\n",
        &format!("<script>window.CEEK_RESULT = {data};</script>\n<script>\n"),
        1,
    );
    axum::response::Html(page).into_response()
}

/// The engine's own query writer: upstream's planner call (`QUERY_SYSTEM`
/// and the grammar's documentation, the schema as the output constraint, T 0,
/// thinking off, one retry when the output does not parse), on the chat
/// client every other model call of this binary uses, so the egress boundary
/// (a host off this machine needs `--query-consent`) and the token ledger
/// are that client's.
struct QueryWriter {
    client: sovereign_enrichment_build::inference_client::DaemonInferenceClient,
    model: String,
}

impl QueryWriter {
    /// The typed query for `question` over `corpus`, how many calls it took,
    /// and the attempts not run. `Err` names why there is none.
    async fn write(
        &self,
        corpus: &str,
        question: &str,
        matching: understanding_atlas::atlas_traversal::typed::NameMatch,
        meaning: Option<&crate::meaning::Embedder>,
    ) -> Result<Written, String> {
        let atlas = paths::index_root(corpus).join("atlas");
        let policies = corpus_engine_atlas_reader::raw::read_atlas_ontology(&atlas)
            .map(|f| f.policies)
            .filter(|p| p.has_declarations())
            .ok_or_else(|| format!("{corpus} declares no ontology, so no query can be written"))?;
        let g = understanding_atlas::atlas_traversal::typed_prompt::query_grammar(&policies);
        let prompt = corpus_engine::enrichment::pipeline::ChatPrompt {
            system: understanding_atlas::atlas_traversal::typed_prompt::QUERY_SYSTEM.to_string(),
            user: format!("{}\n\nQuestion: {question}", g.documentation),
            response_schema: Some(g.schema.clone()),
            response_schema_name: Some("typed_query".to_string()),
            phase_id: None,
            max_output_tokens: Some(QUERY_MAX_TOKENS),
            temperature: Some(0.0),
            thinking_tokens: Some(0),
        };
        // The statement kinds, which have no names (`TypedQuery::unasked_value`).
        let statements: Vec<String> = policies
            .shape
            .types
            .iter()
            .filter(|t| t.kind == understanding_vocab::ontology::decl::TypeKind::Claim)
            .map(|t| t.name.clone())
            .collect();
        let corpus = corpus.to_string();
        let declared = &policies;
        write_query(
            prompt,
            question,
            &statements,
            &self.model,
            |p| async move { self.client.complete(&p).await.map_err(|e| e.to_string()) },
            |q| {
                let corpus = corpus.clone();
                async move {
                    // The store is read from disk; keep that off the runtime.
                    // A store that cannot be read says nothing here: `ask`
                    // reads it next and names why.
                    tokio::task::spawn_blocking(move || {
                        crate::ontology_query::sides_reversed(&corpus, &q, matching)
                    })
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .flatten()
                }
            },
            |q| async move {
                // A listed value of the asked statements cited only by the
                // verb that makes them their subject's asks for none, read
                // by the question's structure (`meaning::question_verb_values`).
                let mut out: Vec<UnmeantValue> =
                    crate::meaning::question_verb_values(&q, declared, question)
                        .into_iter()
                        .map(|(on, f, words, why)| (on, f, words, why, "the question's own verb"))
                        .collect();
                // A listed value is asked for only by words that mean it,
                // read by meaning (`meaning.rs`).
                let asks: Vec<_> = crate::meaning::value_asks(&q, declared)
                    .into_iter()
                    .filter(|a| !out.iter().any(|u| u.0 == a.on && u.1 == a.filter))
                    .collect();
                if asks.is_empty() {
                    return Ok(out);
                }
                let Some(embedder) = meaning else {
                    return Err("this door reads no meaning (`--embed-model`)".to_string());
                };
                out.extend(
                    embedder.unmeant(asks).await?.into_iter().map(|(a, why)| {
                        (a.on, a.filter, a.in_words, why, "which does not mean it")
                    }),
                );
                Ok(out)
            },
        )
        .await
    }
}

/// The listed-value filters a written query picks with words that do not
/// mean the value, or with the question's own verb
/// ([`crate::meaning::question_verb_values`]): (the type the filter is on,
/// the filter, the filter in words, why, what the cited words are when it is
/// dropped). `Err` when they could not be read by meaning.
type Unmeant = Result<Vec<UnmeantValue>, String>;
type UnmeantValue = (
    String,
    understanding_atlas::atlas_traversal::typed::AttrFilter,
    String,
    String,
    &'static str,
);

/// `q` without the filters in `u`.
fn without_unmeant(q: &TypedQuery, u: &[UnmeantValue]) -> TypedQuery {
    q.without_filters(&|t, f| u.iter().any(|(on, g, _, _, _)| on == t && g == f))
        .unwrap_or_else(|| q.clone())
}

/// Each filter in `u` in words, with the words it cited, for `dropped`.
fn unmeant_in_words(u: &[UnmeantValue]) -> Vec<String> {
    u.iter()
        .map(|(_, f, words, _, said)| {
            format!(
                "{words} (asked by \"{}\", {said})",
                f.asked_by.as_deref().unwrap_or_default()
            )
        })
        .collect()
}

/// A written query, the calls it took, each attempt not run (`query`, `why`),
/// and each negated condition the engine dropped from the last attempt (in
/// words) because the question does not ask for it.
type Written = (Value, u32, Vec<Value>, Vec<String>);

/// The writer's attempts over `complete` (the query model). A written query
/// that does not parse, or that the engine refuses by its form alone
/// ([`TypedQuery::negated_twin`]) or for a negation `question` does not ask
/// for ([`TypedQuery::unasked_negation`]), is retried with the query and the reason
/// shown to the model, so it corrects its own query; the engine never edits
/// it (AGENTS rule 8). Why: Qwen4 padded queries with a negated twin of its
/// own condition (wessex-hoard-doc, sep-consciousness-doc dev runs,
/// 2026-12-06), and a grammar instruction against it did not stop it. A twin
/// on the last attempt is handed on as written: `ask` then refuses it as
/// `query_invalid`, the query and its reason in the result. A last attempt
/// that still holds negations the question does not ask for runs without
/// exactly those ([`TypedQuery::without_unasked_negations`]), the written
/// query kept in `not_run` and each dropped condition named for the answer to
/// say: a citation that fails is marked and not trusted, as a quote that does
/// not align is. Why: Qwen4 kept "not linked to any attribution" on its retry
/// and cited "not", which the question does not hold, on 11 of 12 retries
/// (wessex-hoard-doc, 2026-12-07), so ordinary mint questions came back
/// `query_invalid`. The attempts not run come back with their reasons.
///
/// A query the engine would run is first shown to `sides` (the store's
/// [`crate::ontology_query::sides_reversed`]) while a retry is left: when it
/// matches nothing and the same query with one two-party statement's sides
/// swapped (or with one of two statements asking one tie both ways dropped)
/// matches records, it is retried with both readings and what each matches
/// shown, and the writer keeps or swaps them; the engine never swaps them
/// itself. Why: "Whom did Fyodor Pavlovitch marry?" was written with
/// him as the `subject` of a 'wife of' kinship on 3 of 3 asks, and "Who was
/// guardian of Dmitri?" with Dmitri as the guardian on 1 of 3
/// (brothers-karamazov-book-1-doc, 2026-12-07); the schema admits both sides
/// of a statement that joins one type to itself, and only the question says
/// which.
#[allow(clippy::too_many_arguments)]
async fn write_query<F, Fut, G, GFut, H, HFut>(
    first: corpus_engine::enrichment::pipeline::ChatPrompt,
    question: &str,
    statements: &[String],
    model: &str,
    mut complete: F,
    mut sides: G,
    mut values: H,
) -> Result<Written, String>
where
    F: FnMut(corpus_engine::enrichment::pipeline::ChatPrompt) -> Fut,
    Fut: std::future::Future<Output = Result<String, String>>,
    G: FnMut(TypedQuery) -> GFut,
    GFut: std::future::Future<Output = Option<String>>,
    H: FnMut(TypedQuery) -> HFut,
    HFut: std::future::Future<Output = Unmeant>,
{
    let mut prompt = first.clone();
    let mut last = String::new();
    let mut not_run = Vec::new();
    for attempt in 1..=QUERY_ATTEMPTS {
        let raw = match complete(prompt.clone()).await {
            Ok(raw) => raw,
            Err(e) => {
                last = format!("the query model call failed: {e}");
                continue;
            }
        };
        let raw = raw.trim();
        let why = match serde_json::from_str::<TypedQuery>(raw) {
            Ok(q) => match q
                .negated_twin()
                .or_else(|| q.unasked_negation(question))
                .or_else(|| q.unasked_value(question, statements))
            {
                Some(why) if attempt < QUERY_ATTEMPTS => {
                    format!("the engine refused it as query_invalid: {why}")
                }
                Some(why) if q.negated_twin().is_none() => {
                    let (kept, mut dropped) = match q.without_unasked_negations(question) {
                        Some((kept, dropped)) => (kept, dropped),
                        None => (q.clone(), Vec::new()),
                    };
                    let kept = match kept.without_unasked_values(question, statements) {
                        Some((kept, more)) => {
                            dropped.extend(more);
                            kept
                        }
                        None => kept,
                    };
                    let kept = match values(kept.clone()).await {
                        Ok(u) if !u.is_empty() => {
                            dropped.extend(unmeant_in_words(&u));
                            without_unmeant(&kept, &u)
                        }
                        Ok(_) => kept,
                        Err(e) => {
                            not_run.push(json!({ "query": raw, "why": format!("its listed values were not read by meaning: {e}") }));
                            kept
                        }
                    };
                    if dropped.is_empty() {
                        // Only an uncited filter on a listed or measured
                        // attribute is left: it runs as written, the
                        // refusal kept in `not_run`, since taking it out
                        // would answer a broader question as this one.
                        not_run.push(json!({ "query": raw, "why": format!("run as written after the retry: {why}") }));
                        let v: Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
                        return Ok((v, attempt, not_run, dropped));
                    }
                    not_run.push(json!({ "query": raw, "why": format!("the engine refused it as query_invalid: {why}") }));
                    let v = serde_json::to_value(&kept).map_err(|e| e.to_string())?;
                    return Ok((v, attempt, not_run, dropped));
                }
                _ => {
                    // A listed value cited by words that do not mean it:
                    // retried while a retry is left, then dropped and named.
                    let unmeant = if q.negated_twin().is_some() {
                        Vec::new()
                    } else {
                        match values(q.clone()).await {
                            Ok(u) => u,
                            Err(e) => {
                                not_run.push(json!({ "query": raw, "why": format!("its listed values were not read by meaning: {e}") }));
                                Vec::new()
                            }
                        }
                    };
                    if !unmeant.is_empty() {
                        let why =
                            format!("the engine refused it as query_invalid: {}", unmeant[0].3);
                        if attempt == QUERY_ATTEMPTS {
                            not_run.push(json!({ "query": raw, "why": why }));
                            let v = serde_json::to_value(without_unmeant(&q, &unmeant))
                                .map_err(|e| e.to_string())?;
                            return Ok((v, attempt, not_run, unmeant_in_words(&unmeant)));
                        }
                        last = format!("the written query {why}: {raw}");
                        not_run.push(json!({ "query": raw, "why": why }));
                        prompt.user = format!(
                            "{}\n\nYour last query for this question was:\n{raw}\nIt was not run: {why}\nWrite the query again.",
                            first.user
                        );
                        continue;
                    }
                    // The store's word on a two-party statement written one
                    // way round: asked before a retry is left, never on the
                    // last attempt, which runs as written.
                    let reversed = if attempt < QUERY_ATTEMPTS {
                        sides(q).await
                    } else {
                        None
                    };
                    match reversed {
                        Some(why) => format!("matched nothing as written: {why}"),
                        None => {
                            let v: Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
                            return Ok((v, attempt, not_run, Vec::new()));
                        }
                    }
                }
            },
            Err(e) => format!("it did not parse ({e})"),
        };
        last = format!("the written query {why}: {raw}");
        not_run.push(json!({ "query": raw, "why": why }));
        prompt.user = format!(
            "{}\n\nYour last query for this question was:\n{raw}\nIt was not run: {why}\nWrite the query again.",
            first.user
        );
    }
    Err(format!(
        "{last} ({QUERY_ATTEMPTS} calls to {model}); write the query from `grammar` instead"
    ))
}

impl Door {
    /// The records this door serves that hold a documents layer: what the map
    /// draws.
    pub(crate) fn served_records(&self) -> Result<Vec<String>, String> {
        let indexes = paths::indexes_dir();
        let mut ids: Vec<String> = match &self.only {
            Some(only) => only.clone(),
            None => std::fs::read_dir(&indexes)
                .map_err(|e| format!("{}: {e}", indexes.display()))?
                .flatten()
                .filter(|e| e.path().is_dir())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect(),
        };
        ids.retain(|id| {
            indexes
                .join(id)
                .join(corpus_index::index::DOCUMENTS_DIRNAME)
                .is_dir()
        });
        ids.sort();
        Ok(ids)
    }

    pub(crate) fn notebook(&self) -> &[std::path::PathBuf] {
        &self.notebook
    }

    /// The tokens a result is fitted to when its caller names none.
    pub(crate) fn result_budget(&self) -> u64 {
        self.result_budget
    }

    /// Whether this door runs deep research, and whether it can search the
    /// web for it.
    pub(crate) fn researches(&self) -> (bool, bool) {
        match &self.research {
            Some((_, s)) => (true, s.web.is_some()),
            None => (false, false),
        }
    }

    /// The served corpora that hold an evidence graph, sorted.
    pub(crate) fn served_graphs(&self) -> Result<Vec<String>, String> {
        let indexes = paths::indexes_dir();
        let mut ids: Vec<String> = match &self.only {
            Some(only) => only.clone(),
            None => std::fs::read_dir(&indexes)
                .map_err(|e| format!("{}: {e}", indexes.display()))?
                .flatten()
                .filter(|e| e.path().is_dir())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect(),
        };
        ids.retain(|id| has_graph(&indexes.join(id)));
        ids.sort();
        Ok(ids)
    }

    /// `research`: start a deep-research run (`question`), or collect one
    /// (`task`). A run outlasts a host's wait on one tool call, so the door
    /// hands back a task to poll rather than holding the call open.
    fn research(&self, args: &Value, ctx: &McpRequestContext) -> ToolOutcome {
        let Some((tasks, settings)) = &self.research else {
            return ToolOutcome::refusal(
                "this door has no research model (start it with --research-model and --research-base-url, or set [research] in the config file), so it cannot run deep research",
            );
        };
        let budget = args["budget"].as_u64().unwrap_or(self.result_budget);
        if let Some(task) = args["task"].as_str().filter(|t| !t.is_empty()) {
            return match tasks.poll(task) {
                Ok((text, out)) if out["state"] == "running" => {
                    ToolOutcome::answer(text, Some(out))
                }
                Ok((_, out)) => {
                    if let Some(scoped) = &ctx.corpus
                        && out["corpus"].as_str() != Some(scoped.as_str())
                    {
                        return ToolOutcome::refusal(format!(
                            "this connection is scoped to `{scoped}`; task `{task}` is not over it"
                        ));
                    }
                    ToolOutcome::answer(crate::research::render(&out, budget), Some(out))
                }
                Err(why) => ToolOutcome::refusal(why),
            };
        }
        let corpus = args["corpus"].as_str().unwrap_or_default();
        if let Err(why) = self.admitted(corpus, ctx) {
            return ToolOutcome::refusal(why);
        }
        let Some(question) = args["question"].as_str().filter(|q| !q.trim().is_empty()) else {
            return ToolOutcome::refusal(
                "`research` needs a `question` (to start a run) or a `task` (to collect one)",
            );
        };
        let mut settings = settings.clone();
        if let Some(s) = args["source"].as_str() {
            match crate::research::Source::parse(s) {
                Ok(crate::research::Source::Web) if settings.web.is_none() => {
                    return ToolOutcome::refusal(
                        "this door has no web search service ([search] in the config file), so it cannot research the web",
                    );
                }
                Ok(source) => settings.source = source,
                Err(e) => return ToolOutcome::refusal(e),
            }
        }
        if let Some(n) = args["max_calls"].as_u64() {
            settings.max_calls = Some(n.clamp(1, u32::MAX as u64) as u32);
        }
        match tasks.start(corpus, question, settings.clone()) {
            Ok(id) => ToolOutcome::answer(
                format!(
                    "Started research task {id} over {corpus} ({} round(s), {} search(es), {} fetch(es), model {}). It takes minutes. Call `research` with task \"{id}\" to collect the result; the result is research grade, not an answer from the evidence graph.",
                    settings.max_rounds, settings.search, settings.fetch, settings.model
                ),
                Some(
                    json!({ "task": id, "state": "running", "corpus": corpus, "question": question, "grade": crate::research::GRADE }),
                ),
            ),
            Err(why) => ToolOutcome::refusal(why),
        }
    }

    fn admitted(&self, corpus: &str, ctx: &McpRequestContext) -> Result<(), String> {
        if corpus.is_empty() || corpus.contains('/') || corpus.contains("..") {
            return Err(format!("`{corpus}` is not a corpus id"));
        }
        if let Some(only) = &self.only {
            if !only.iter().any(|c| c == corpus) {
                return Err(format!(
                    "this door serves {} only; `{corpus}` is not one of them",
                    only.join(", ")
                ));
            }
        }
        if let Some(scoped) = &ctx.corpus {
            if scoped != corpus {
                return Err(format!(
                    "this connection is scoped to `{scoped}`; `{corpus}` is not it"
                ));
            }
        }
        if !paths::index_root(corpus).is_dir() {
            return Err(format!(
                "no corpus `{corpus}` is installed here; call `corpora` for what is"
            ));
        }
        Ok(())
    }
}

fn tools() -> Value {
    let corpus =
        json!({ "type": "string", "description": "The corpus id, as `corpora` lists it." });
    json!([
        {
            "name": "corpora",
            "title": "Records held",
            "description": "List the records (corpora) held on this computer: each one's id and whether it has an evidence graph that `ask` can query. Pass `corpus` for one record's state: its current source snapshot, the earlier snapshots kept, and its custody (who may see it).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "match": { "type": "string", "description": "Only ids containing this text." },
                    "corpus": { "type": "string", "description": "One corpus id, for its state." }
                }
            },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "grammar",
            "title": "What can be asked",
            "description": "The grammar of one record's evidence graph: the kinds of things it holds, the claims and relations declared about them, and the JSON schema of a typed query. Read it before writing a query for `ask`.",
            "inputSchema": {
                "type": "object",
                "properties": { "corpus": corpus },
                "required": ["corpus"]
            },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "ask",
            "title": "Ask the graph",
            "description": "Run one typed query over a record's evidence graph. Returns the answer word (stated, derived, searched not found, not searched), the rows with the quoted words each rests on and a `[cite:...]` token per claim, and what was searched; or a refusal naming what is wrong with the query.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "corpus": corpus,
                    "query": { "type": "object", "description": "A typed query, as `grammar`'s schema defines it. Name in its `not_expressed` every part of the question it does not express; the answer is then not called stated." },
                    "question": { "type": "string", "description": "The person's question in words. Without `query`, the engine writes the query itself (only when this door has a query model); with one, each negated condition's `asked_by` is checked against it." },
                    "snapshot": { "type": "string", "description": "Optional: a source snapshot sha256 from `corpora`, to ask the record as it stood then." },
                    "budget": { "type": "integer", "minimum": 1, "description": "Optional: the most tokens of result you can take. The result is fitted to it: coverage detail first, then rows, each named and counted, never dropped. Default: the door's." },
                    "rows_from": { "type": "integer", "minimum": 0, "description": "Optional: show rows from this one on, to page through an answer whose rows did not all fit (a result says where the next page starts)." },
                    "keep": { "type": "boolean", "description": "Optional: keep this question when the person asks to keep or follow it. The engine stores the question, its typed query and this answer, runs the query again after every update of the record, and `changed` shows the answer when it changes." }
                },
                "required": ["corpus"]
            },
            "annotations": { "readOnlyHint": true },
            "_meta": receipt_meta()
        },
        {
            "name": "check",
            "title": "Check an answer",
            "description": "Check a written answer against the record: each sentence is shown beside the words its `[cite:...]` tokens open to, and any sentence that is uncited or whose citation does not hold is named with its fault. Pass the typed query the answer was written from, when there was one.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "corpus": corpus,
                    "question": { "type": "string", "description": "The person's question." },
                    "answer": { "type": "string", "description": "The answer text, with its [cite:...] tokens." },
                    "query": { "type": "object", "description": "Optional: the typed query the answer was written from." }
                },
                "required": ["corpus", "question", "answer"]
            },
            "annotations": { "readOnlyHint": true },
            "_meta": receipt_meta()
        },
        {
            "name": "changed",
            "title": "What changed",
            "description": "What a change to the record touched. With only `corpus`: the kept questions whose answer changed since the person last looked, each with the answer before and now, the rows added and removed and the cited words that changed. With `from`: every claim, relation and record held at that earlier source snapshot, judged against the current one as still held or invalidated, with the reason.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "corpus": corpus,
                    "from": { "type": "string", "description": "Optional: an earlier source snapshot sha256, from `corpora`, for the claims the change since then invalidated." },
                    "mark_seen": { "type": "boolean", "description": "Optional, with no `from`: mark the changed kept answers listed as seen, once they are shown to the person. Later changes are compared with them." }
                },
                "required": ["corpus"]
            },
            "annotations": { "readOnlyHint": false }
        },
        {
            "name": "research",
            "title": "Research an open question",
            "description": "Work an open question through the deep-research system over one record, for a question `ask` cannot express. The run takes minutes, so the first call starts it and returns a `task`; call again with that `task` until the result comes back. The result is research grade, not an answer word: the DR's report, with each quote it cites aligned against the record's text (aligned quotes carry a `[cite:...]` token where the record has a pinned claim there; the rest are named unaligned). Its other sentences are not held by the record: say so when you pass it on.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "corpus": corpus,
                    "question": { "type": "string", "description": "The open question, to start a run." },
                    "task": { "type": "string", "description": "A task id a previous `research` call returned, to collect its result." },
                    "budget": { "type": "integer", "minimum": 1, "description": "Optional: the most tokens of result you can take; the report is cut to fit, the cut named. Default: the door's." },
                    "max_calls": { "type": "integer", "minimum": 1, "description": "Optional, to start a run: the most model calls it may make. Past it the run's check of its claims stops, and the report says how many were not checked. Default: no cap." },
                    "source": { "type": "string", "enum": ["record", "web"], "description": "Optional, to start a run: what it searches. `record` (the default unless the door is set otherwise) searches the record; `web` searches the web through the door's search service, so the run's search queries leave this machine for it. Refused when the door has none." }
                }
            },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "documents",
            "title": "Filter the documents",
            "description": "Filter one record's documents by their own fields and by exact words in their text, with no model in the way; then list them (with the passages around each match), count them, or group them by a field. `describe: true` lists the fields the documents carry and their commonest values: call it first. Every result says how many documents the record holds, how many the field filter kept and how many the text matched, so a match of none is a searched-not-found over that scope. To find what someone said for or against a thing, match the thing's names (its other names, products, people); words of praise or blame find some stands quickly but miss the rest, so never search by them alone; then read the passages and judge. To pair what people said with what they hold, run one topic at a time with `join`, its other side kept to that topic's field values. Matches past the listed rows come as `index` lines (key, title and the document's opening words): an answer is often in one, so `read` those that may hold it. Matches past those come as `conversations` lines, one per conversation with its match count and dates: open those on the subject. A record whose documents form conversations names its conversation field in `describe`'s `settings`: add `expand_by` on it so each match brings its conversation. When a listing runs out, `more.dates` says how far its dates reached: narrow by date or sort by it, descending, for the latest.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "corpus": corpus,
                    "describe": { "type": "boolean", "description": "List the record's name (which says whose it is, so \"me\" in a question about a mailbox is its owner), the fields, how many documents carry each, their distinct and commonest values (a list field's members, marked `list`), a numeric or ISO-date field's range, and the record's `settings` (its conversation and date fields) when it has any. Ignores the rest." },
                    "where": { "type": "object", "description": "Field conditions, all of which must hold. A bare value is equality (case folded; numbers compared as numbers). An object names operators: eq, ne, in (a list), gt, gte, lt, lte (as numbers when both sides read as numbers, else as text, so ISO dates order), contains (a substring, case folded), exists (true or false). On a list field (`describe` marks it `list`, as a mail's to_names) a condition holds when any member meets it, `ne` when none equals it. `doc` (the key), `source` and `title` are fields too, where a document has no field of that name. Example: {\"kind\": \"trade\", \"amount_low\": {\"gt\": 1000000}, \"date\": {\"gte\": \"2025-01-01\"}}." },
                    "text_any": { "type": ["string", "array"], "items": { "type": "string" }, "description": "Keep documents whose text holds any of these words or phrases: whole words, case folded, exact spelling. A trailing * matches any ending (insur* is insurer, insurers, insurance). A paraphrase is not matched, so list the other names a thing goes by." },
                    "text_all": { "type": ["string", "array"], "items": { "type": "string" }, "description": "Keep documents whose text holds every one of these." },
                    "text_none": { "type": ["string", "array"], "items": { "type": "string" }, "description": "Drop documents whose text holds any of these." },
                    "text_groups": { "type": "array", "items": { "type": "array", "items": { "type": "string" } }, "description": "Keep documents whose text holds at least one phrase from each list: any of these AND any of those. Example: [[\"insur*\", \"drug compan*\", \"big pharma\"], [\"greed*\", \"goug*\", \"ripping off\"]]." },
                    "text_values": { "type": "object", "description": "Keep documents whose text names one of the values a field takes over the documents another filter keeps, each value found as a phrase (its words in order, case folded). `where`: that other filter; `field`: the field (as issuer); `min_letters`: skip shorter values (default 3). The result lists `terms_found`: each value found and in how many documents. Example: which companies Khanna traded do his speeches name: {\"where\": {\"kind\": \"speech\", \"member_id\": \"K000389\"}, \"text_values\": {\"where\": {\"kind\": \"trade\", \"member_id\": \"K000389\"}, \"field\": \"issuer\"}}. A value is matched as written: a company filed as ALPHABET does not match Google, and a value that is also a common word matches that word, so read the passages." },
                    "join": { "type": "object", "description": "Set the kept documents beside other documents that share a field's value, and list only the values both hold. `on`: the shared field (as member_id). `where`, `text_any`, `text_all`, `text_none`, `text_groups`: the other side's filter. `group_by`: count the other side's documents by this field per value (as industry), as [value, count] pairs most first; else its rows are listed (`show` picks their fields). Example: speeches criticizing an industry beside the same member's trades: {\"where\": {\"kind\": \"speech\"}, \"text_groups\": [...], \"join\": {\"on\": \"member_id\", \"where\": {\"kind\": \"trade\"}, \"group_by\": \"industry\"}}. `label`: a field naming each value (as common_name). The kept rows carry only their key, title and passages unless `show` names fields. `limit`/`offset` page the values; `per_value` caps the documents listed per value (default 5)." },
                    "per_value": { "type": "integer", "minimum": 0, "description": "With `join`: documents listed per shared value, each side; default 5." },
                    "expand_by": { "type": "string", "description": "Also list every document that shares this field's value with a kept one, whatever the filters, each marked `via` and kept with its group; on the record's conversation field (`describe` names it), its settings may bound a group by days and by size, and a value past the size is skipped and named. A reply seldom repeats the words searched for." },
                    "group_by": { "type": "string", "description": "Count the kept documents by this field's value (a list field: by each member, a document under each of its members), most first, as [value, documents] pairs ([value, documents, matches] when text was asked)." },
                    "group_values": { "type": "string", "description": "With group_by: another field whose distinct values each group lists, appended to its entry (who traded a stock, and when: group_by the member, group_values the date)." },
                    "bucket": { "type": "string", "enum": ["day", "week", "month", "year"], "description": "With group_by: read ISO dates, in the grouped field and in group_values, as their day, week (named by its Monday), month or year: documents by month is group_by the date field with bucket month." },
                    "max_chars": { "type": "integer", "minimum": 1, "description": "Rows stop once the listing reaches about this many characters (default 10000; at least one row). Every match past the rows is then an `index` line (its key, title, the `show` fields and its match count; `index.columns` names them) to `index_chars`: open the ones that may answer with `read`, or page full rows from `more.next_offset`. When the lines do not all fit, they are spread evenly over every match past the rows (in `sort_by`'s order, else by date), each with `skipped`, the matches between it and the line above: narrow `where` to a stretch to see it in full. `more.not_listed` counts matches in neither." },
                    "index_chars": { "type": "integer", "minimum": 0, "description": "Characters of `index` lines past the rows; default 16000, 0 for none. Each line ends with the document's own opening words (`text`, up to 240 characters)." },
                    "map_chars": { "type": "integer", "minimum": 0, "description": "Characters of `conversations` lines; default 8000, 0 for none. When the record names a conversation field (`describe`'s `settings`), the matches a listing neither lists nor indexes, and all the matches of a count, are mapped one line per conversation: its value, how many matches it holds, their first and last dates, and the keys of one of up to 3 (open them with `read`); list a bigger one with `where` on that field. Largest first." },
                    "count_only": { "type": "boolean", "description": "Return only the counts (and the `conversations` map, see `map_chars`)." },
                    "sort_by": { "type": "string", "description": "Order the rows and index lines by this field (numbers as numbers; ISO dates as dates); with `descending`, newest first. Unsorted, they come in the record's own order." },
                    "descending": { "type": "boolean" },
                    "show": { "type": "array", "items": { "type": "string" }, "description": "The fields to list per row, each whole; when absent, all of them, shortened (long lists and text cut, empty fields left out; `cut` names what was)." },
                    "limit": { "type": "integer", "minimum": 0, "description": "Rows (or groups) listed; default 20 (200 groups)." },
                    "offset": { "type": "integer", "minimum": 0, "description": "Skip this many rows, to page." },
                    "passages": { "type": "integer", "minimum": 0, "description": "Passages listed per document around its matches; default 2, 0 for none. A listed row also carries `lead`, passages or not: the document's own opening (up to 500 characters; above any quoted text, where the record's settings mark it) with its cite token, unless a passage starts there." },
                    "window": { "type": "integer", "minimum": 0, "description": "Characters either side of a match; default 250." }
                },
                "required": ["corpus"]
            },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "read",
            "title": "Read a document",
            "description": "Open one record's documents by `doc` (the key `documents` lists, or 12 or more of its first characters): the text whole (paged by `from` and `max_chars`), or with `around` only every passage holding those words. Each passage (and a whole-text page) carries its offsets into the document's stored text and the `[cite:...]` token that cites it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "corpus": corpus,
                    "doc": { "type": ["string", "array"], "items": { "type": "string" }, "description": "One document key or a list of them." },
                    "around": { "type": ["string", "array"], "items": { "type": "string" }, "description": "Return only the passages around these words or phrases (whole words, case folded)." },
                    "from": { "type": "integer", "minimum": 0, "description": "The character to start at; default 0." },
                    "max_chars": { "type": "integer", "minimum": 1, "description": "Characters returned per document; default 12000." },
                    "window": { "type": "integer", "minimum": 0, "description": "With `around`: characters either side of a match; default 250." }
                },
                "required": ["corpus", "doc"]
            },
            "annotations": { "readOnlyHint": true }
        }
    ])
}

/// `documents` and `read` (gather.rs): the record's documents, filtered or
/// opened, with no model. The text carries the whole result after its
/// summary line: a client that hands its model only the text part (not
/// `structuredContent`) would otherwise see a count and no rows.
fn gathered(name: &str, args: &Value) -> Answered {
    let corpus = str_arg(args, "corpus")?;
    let docs = crate::gather::load_kept(&paths::index_root(corpus))?;
    let (line, out) = if name == "read" {
        let out = crate::gather::read(&docs, args)?;
        let n = out["documents"].as_array().map_or(0, Vec::len);
        (format!("{n} document(s) opened."), out)
    } else {
        let cfg = gather_settings(corpus)?;
        let mut out = crate::gather::documents_with(&docs, args, &cfg)?;
        let line = if args["describe"] == true {
            // The record's name, as its owner gave it at install, says whose
            // it is: a mailbox's questions say "me" and "I", and Q9 through
            // the door (Qwen4, 2026-12-11) had no way to know who that was.
            let named = record_name(corpus);
            if let Some(n) = &named {
                out["record"] = json!(n);
            }
            format!(
                "{}{} documents; {} fields.",
                named.map(|n| format!("{n}: ")).unwrap_or_default(),
                out["documents"],
                out["fields"].as_array().map_or(0, Vec::len)
            )
        } else {
            crate::gather::summary(&out)
        };
        (line, out)
    };
    let mut out = out;
    if let Some(budget) = result_chars()? {
        crate::gather::fit(&mut out, budget);
    }
    Ok((format!("{line}\n{out}"), out))
}

/// The most characters of JSON a `documents` or `read` reply may carry: the
/// door's `CEEK_RESULT_CHARS`, set where it serves a client that sets larger
/// replies aside (Claude Code, past about 50 KB). Unset, there is no limit:
/// the harness's own calls list whole match sets. A value that is not a
/// positive whole number is refused, not ignored.
fn result_chars() -> Result<Option<usize>, String> {
    match std::env::var("CEEK_RESULT_CHARS") {
        Err(_) => Ok(None),
        Ok(s) => match s.trim().parse::<usize>() {
            Ok(n) if n > 0 => Ok(Some(n)),
            _ => Err(format!(
                "CEEK_RESULT_CHARS is {s:?}: give a positive whole number of characters, or unset it"
            )),
        },
    }
}

/// A record's gathering settings: the `[gather]` table of the recipe it was
/// installed from (`<data-root>/recipes/<id>/recipe.toml`). A record with
/// no registered recipe (a published package) has none; a table that does
/// not parse is refused, never defaulted.
pub(crate) fn gather_settings(corpus: &str) -> Result<crate::gather::Config, String> {
    let path = paths::recipes_dir().join(corpus).join("recipe.toml");
    match std::fs::read_to_string(&path) {
        Ok(text) => crate::gather::settings_from_recipe(&text)
            .map_err(|e| format!("{corpus}'s settings ({}): {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(format!("{corpus}'s recipe ({}): {e}", path.display())),
    }
}

/// A record's name as its recipe (or its owner at install) gave it, from
/// the index's `_corpus_meta.json`; `None` when the record names none.
pub(crate) fn record_name(corpus: &str) -> Option<String> {
    let meta = std::fs::read(paths::index_root(corpus).join("_corpus_meta.json")).ok()?;
    let meta: Value = serde_json::from_slice(&meta).ok()?;
    meta["corpus_name"]
        .as_str()
        .filter(|n| !n.is_empty() && *n != corpus)
        .map(str::to_string)
}

/// A tool's link to the receipt: MCP Apps' `_meta.ui.resourceUri`, and the
/// flat `ui/resourceUri` key earlier hosts read.
fn receipt_meta() -> Value {
    json!({ "ui": { "resourceUri": RECEIPT_URI }, "ui/resourceUri": RECEIPT_URI })
}

/// The door's request handler: the ported dispatcher, plus the one resource
/// the receipt needs (`resources/list`, `resources/read`) and its capability
/// in `initialize`. Why a wrapper, not a change to the dispatcher: the
/// dispatcher is a lifted file (rule 1), and its port trait
/// (`McpRequestHandler`) is the seam upstream made for a host with methods of
/// its own.
struct DoorHandler {
    inner: McpDispatcher<Door>,
}

impl McpRequestHandler for DoorHandler {
    async fn handle(
        &self,
        req: JsonRpcRequest,
        ctx: &McpRequestContext,
    ) -> Option<JsonRpcResponse> {
        let (Some(id), method) = (req.id.clone(), req.method.clone()) else {
            return self.inner.dispatch(req, ctx).await;
        };
        match method.as_str() {
            "resources/list" => Some(JsonRpcResponse::result(
                id,
                json!({ "resources": [{ "uri": RECEIPT_URI, "name": "receipt", "title": "Receipt",
                    "description": "The view of an answer: its word, the words it rests on, and what was searched.",
                    "mimeType": RECEIPT_MIME }] }),
            )),
            "resources/read" => {
                let uri = req
                    .params
                    .as_ref()
                    .and_then(|p| p["uri"].as_str())
                    .unwrap_or("");
                Some(if uri == RECEIPT_URI {
                    JsonRpcResponse::result(
                        id,
                        json!({ "contents": [{ "uri": RECEIPT_URI, "mimeType": RECEIPT_MIME,
                            "text": RECEIPT_HTML }] }),
                    )
                } else {
                    JsonRpcResponse::error(id, -32002, format!("resource not found: {uri}"))
                })
            }
            "resources/templates/list" => Some(JsonRpcResponse::result(
                id,
                json!({ "resourceTemplates": [] }),
            )),
            _ => {
                let mut reply = self.inner.dispatch(req, ctx).await?;
                if method == "initialize" {
                    if let Some(result) = reply.result.as_mut() {
                        result["capabilities"]["resources"] = json!({});
                    }
                }
                Some(reply)
            }
        }
    }
}

/// The stdio framing over [`DoorHandler`]: one JSON-RPC body per line, one
/// reply per line, a line that is not JSON answered -32700. The dispatcher's
/// own `serve_stdio` answers only its own methods, so the receipt's resource
/// would be missing there.
async fn serve_stdio(handler: &DoorHandler) -> std::io::Result<()> {
    let mut lines = tokio::io::BufReader::new(tokio::io::stdin()).lines();
    let mut stdout = tokio::io::stdout();
    let ctx = McpRequestContext::default();
    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(body) => match dispatch_body(handler, body, &ctx).await {
                Some(reply) => reply,
                None => continue,
            },
            Err(e) => json!(JsonRpcResponse::error(
                Value::Null,
                -32700,
                format!("parse error: {e}")
            )),
        };
        stdout.write_all(format!("{reply}\n").as_bytes()).await?;
        stdout.flush().await?;
    }
    Ok(())
}

impl McpToolHost for Door {
    fn instructions(&self) -> Option<String> {
        Some(INSTRUCTIONS.to_string())
    }

    fn list(&self, _ctx: &McpRequestContext) -> Value {
        tools()
    }

    async fn call(&self, name: &str, args: &Value, ctx: &McpRequestContext) -> Option<ToolOutcome> {
        if !matches!(
            name,
            "corpora" | "grammar" | "ask" | "check" | "changed" | "research" | "documents" | "read"
        ) {
            return None;
        }
        if name == "research" {
            return Some(self.research(args, ctx));
        }
        if name != "corpora" || args.get("corpus").is_some() {
            let corpus = args["corpus"].as_str().unwrap_or_default();
            if let Err(why) = self.admitted(corpus, ctx) {
                return Some(ToolOutcome::refusal(why));
            }
        }
        let only = self.only.clone();
        let scoped = ctx.corpus.clone();
        let name = name.to_string();
        let mut args = args.clone();
        // An ask with a question and no query: the engine writes the query,
        // and the result says it did and what it cost.
        let mut written: Option<Value> = None;
        if name == "ask" && args["query"].is_null() {
            let Some(question) = args["question"].as_str().filter(|q| !q.is_empty()) else {
                return Some(ToolOutcome::refusal(
                    "`ask` needs a `query` (or a `question`, when this door has a query model)",
                ));
            };
            let Some(writer) = &self.writer else {
                return Some(ToolOutcome::refusal(
                    "this door has no query model, so it cannot write the query: call `grammar` and send a typed `query`",
                ));
            };
            let corpus = args["corpus"].as_str().unwrap_or_default().to_string();
            match writer
                .write(&corpus, question, self.name_match, self.meaning.as_deref())
                .await
            {
                Ok((query, calls, not_run, dropped)) => {
                    args["query"] = query.clone();
                    let mut w = json!({ "query": query, "model": writer.model, "calls": calls });
                    if !not_run.is_empty() {
                        w["not_run"] = json!(not_run);
                    }
                    if !dropped.is_empty() {
                        w["dropped"] = json!(dropped);
                    }
                    written = Some(w);
                }
                Err(why) => return Some(ToolOutcome::refusal(why)),
            }
        }
        // A name no record carries, read by meaning when this door can, and
        // said in the answer (`meaning.rs`). Not at a past snapshot, whose
        // records are not the current ones read here.
        let mut by_meaning: Vec<Value> = Vec::new();
        if let (true, Some(embedder), false) =
            (name == "ask", &self.meaning, args["snapshot"].is_string())
        {
            let corpus = args["corpus"].as_str().unwrap_or_default().to_string();
            let (query, read) = embedder
                .read(&corpus, &args["query"], self.name_match)
                .await;
            if read.iter().any(|r| r["read_as"].is_string()) {
                args["query"] = query;
            }
            by_meaning = read;
        }
        let receipts = self.receipts.clone();
        let budget = args["budget"].as_u64().unwrap_or(self.result_budget);
        let rows_from = args["rows_from"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0);
        let matching = self.name_match;
        // Every verb reads the store from disk; keep that off the runtime.
        let ran = tokio::task::spawn_blocking(move || match name.as_str() {
            "corpora" => corpora(&args, only.as_deref(), scoped.as_deref()),
            "grammar" => grammar(&args),
            "documents" | "read" => gathered(&name, &args),
            "ask" => ask(&args, matching).map(|(_, mut out)| {
                if out["refusal"].is_null() {
                    crate::meaning::mark(&mut out, &by_meaning);
                }
                if let Some(w) = written {
                    mark_dropped(&mut out, &w["dropped"]);
                    out["written_by_engine"] = w;
                }
                // The receipt holds the whole answer; what the reader is
                // handed is fitted to its budget.
                let corpus = args["corpus"].as_str().unwrap_or_default();
                keep_receipt(receipts.as_deref(), "ask", corpus, &mut out);
                if args["keep"] == true {
                    match keep_question(corpus, &args, matching, &out) {
                        Ok(entry) => {
                            out["kept"] = json!({ "id": entry["id"], "question": entry["question"] })
                        }
                        Err(why) => note(&mut out, format!("this question was not kept: {why}")),
                    }
                }
                match crate::kept::counts(corpus) {
                    Ok((_, n)) if n > 0 => out["kept_changed"] = json!(n),
                    Ok(_) => {}
                    Err(why) => note(&mut out, format!("the kept questions could not be read: {why}")),
                }
                crate::fit::fit(&mut out, budget, rows_from, &ask_size);
                (ask_text(&out), out)
            }),
            "check" => check(&args).map(|(mut text, mut out)| {
                let corpus = args["corpus"].as_str().unwrap_or_default();
                keep_receipt(receipts.as_deref(), "check", corpus, &mut out);
                // The record's rows are the query's whole answer again, which
                // the model already holds from `ask`: in Open WebUI on
                // 2026-12-06 a second `check` carried them back into a 32k
                // context and overflowed it (34,043 tokens). The receipt keeps
                // them; the reader is told how many and where.
                if let Some(n) = out["record"]["rows"].as_array().map(Vec::len) {
                    out["record"]["rows"] = Value::Null;
                    out["record"]["rows_not_listed"] = json!({
                        "count": n,
                        "kept_in": if out["receipt_url"].is_string() { "the receipt" } else { "the `ask` result" },
                    });
                }
                compact_check(&mut out);
                if let Some(url) = out["receipt_url"].as_str() {
                    text.push_str(&format!("\n[Open the receipt]({url})\n"));
                }
                for n in out["notes"].as_array().into_iter().flatten() {
                    text.push_str(&format!("\n_{}_\n", n.as_str().unwrap_or_default()));
                }
                (text, out)
            }),
            _ => changed(&args),
        })
        .await;
        Some(match ran {
            Ok(Ok((text, structured))) => ToolOutcome::answer(text, Some(structured)),
            Ok(Err(why)) => ToolOutcome::refusal(why),
            Err(e) => ToolOutcome::refusal(format!("the tool stopped: {e}")),
        })
    }
}

type Answered = Result<(String, Value), String>;

fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("`{key}` is required"))
}

/// Whether an answer from this index can be checked: it keeps the record's
/// documents as a corpus index (`_corpus_meta.json`) or a published package
/// (`cec-manifest.json`), which is what `verify` reopens citations from. A
/// graph-only index (an atlas with no documents beside it) answers `ask` but
/// cannot reopen a single quote.
fn checkable(index: &Path) -> bool {
    index.join("_corpus_meta.json").is_file() || index.join("cec-manifest.json").is_file()
}

/// Whether an index holds an evidence graph with declared types.
fn has_graph(index: &Path) -> bool {
    index.join("atlas").join("ontology.json").is_file()
        && index.join("atlas").join("atoms.json").is_file()
}

/// Add `pinned` to a record's entry and, for one with no graph or no read
/// pins (so no answer from it carries a token), what builds it: `build`, the
/// one command, or `build_note`, why there is none (docs/UI_LAYER_SPEC.md
/// §7.1).
fn add_build(entry: &mut Value, corpus: &str, pinned: bool) {
    entry["pinned"] = json!(pinned);
    if pinned {
        return;
    }
    match crate::full_install::build_for(corpus) {
        crate::full_install::Build::Command(c) => entry["build"] = json!(c),
        crate::full_install::Build::None(why) => entry["build_note"] = json!(why),
    }
}

/// The words [`add_build`]'s fields say in a listing line.
fn build_words(entry: &Value) -> String {
    // A record with no graph already says so; one with a graph is told what
    // it lacks.
    let lacks = if entry["graph"] == true {
        "no read pins, so its answers' rows carry no token; "
    } else {
        ""
    };
    match (entry["build"].as_str(), entry["build_note"].as_str()) {
        (Some(command), _) => format!(" ({lacks}`{command}` builds its graph with pins)"),
        (None, Some(why)) => format!(" ({lacks}{why})"),
        (None, None) => String::new(),
    }
}

fn corpora(args: &Value, only: Option<&[String]>, scoped: Option<&str>) -> Answered {
    if let Some(corpus) = args["corpus"].as_str() {
        return corpus_state(corpus);
    }
    let needle = args["match"].as_str().unwrap_or_default();
    let indexes = paths::indexes_dir();
    let mut ids: Vec<String> = match only {
        Some(only) => only.to_vec(),
        None => std::fs::read_dir(&indexes)
            .map_err(|e| format!("{}: {e}", indexes.display()))?
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect(),
    };
    ids.retain(|id| id.contains(needle) && scoped.is_none_or(|s| s == id));
    ids.sort();
    let total = ids.len();
    // Counted over every record matched, not only those listed: a changed
    // answer on a record past the list is still one the person has.
    let changed_total: usize = ids
        .iter()
        .filter_map(|id| crate::kept::counts(id).ok())
        .map(|(_, changed)| changed)
        .sum();
    let listed: Vec<Value> = ids
        .iter()
        .take(LIST_LIMIT)
        .map(|id| {
            let at = indexes.join(id);
            let graph = has_graph(&at);
            let mut c = json!({ "corpus": id, "graph": graph, "checkable": checkable(&at) });
            if let Some(n) = record_name(id) {
                c["name"] = json!(n);
            }
            add_build(&mut c, id, graph && crate::full_install::pinned(&at));
            // Kept questions are named only where there are some.
            match crate::kept::counts(id) {
                Ok((0, _)) => {}
                Ok((kept, changed)) => {
                    c["kept"] = json!(kept);
                    c["kept_changed"] = json!(changed);
                }
                Err(why) => c["kept_error"] = json!(why),
            }
            c
        })
        .collect();
    let more = total.saturating_sub(listed.len());
    let mut text = format!("{total} record(s) held");
    if !needle.is_empty() {
        text.push_str(&format!(" with `{needle}` in the id"));
    }
    text.push_str(".\n");
    if changed_total > 0 {
        text.push_str(&format!(
            "{changed_total} of your saved answers changed since you last looked: call `changed` with the record named below.\n"
        ));
    }
    for c in &listed {
        text.push_str(&format!(
            "- {}{}{}{}{}\n",
            c["corpus"].as_str().unwrap_or_default(),
            c["name"].as_str().map(|n| format!(" ({n})")).unwrap_or_default(),
            match (c["graph"] == true, c["checkable"] == true) {
                (true, true) => "",
                (true, false) => " (graph only: its documents are not kept here, so `check` cannot reopen what an answer cites)",
                (false, _) => " (no evidence graph: `ask` cannot query it)",
            },
            build_words(c),
            kept_words(c)
        ));
    }
    if more > 0 {
        text.push_str(&format!(
            "{more} more not listed; pass `match` to narrow the list.\n"
        ));
    }
    let mut out = json!({ "total": total, "corpora": listed, "not_listed": more });
    if changed_total > 0 {
        out["kept_changed"] = json!(changed_total);
    }
    Ok((text, out))
}

/// A record's kept questions in words, for its line in `corpora`.
fn kept_words(c: &Value) -> String {
    if let Some(why) = c["kept_error"].as_str() {
        return format!(" (its kept questions could not be read: {why})");
    }
    match (c["kept"].as_u64(), c["kept_changed"].as_u64()) {
        (Some(k), Some(0)) => format!(" ({k} saved answer(s), none changed)"),
        (Some(k), Some(n)) => format!(" ({n} of your {k} saved answers changed)"),
        _ => String::new(),
    }
}

/// One record's state: its graph, its current and archived source
/// snapshots, and its custody as its installed recipe declares it. A recipe
/// that declares none is `unknown`, which the layer treats as not public
/// (docs/UI_LAYER_SPEC.md §5).
fn corpus_state(corpus: &str) -> Answered {
    let root = paths::index_root(corpus);
    let current = corpus_index::index::history::source_snapshot(&root)
        .map_err(|e| format!("{corpus}: the current source snapshot could not be read: {e}"))?;
    let mut kept: Vec<String> = corpus_index::index::history::archive_ids(&root)
        .map_err(|e| format!("{corpus}: the archived snapshots could not be read: {e}"))?
        .into_iter()
        .map(|a| a.snapshot)
        .collect();
    kept.dedup();
    let recipe = corpus_engine::recipe_install::recipe_path_in(&paths::recipes_dir(), corpus);
    let custody = std::fs::read_to_string(&recipe)
        .ok()
        .and_then(|t| toml::from_str::<toml::Value>(&t).ok())
        .and_then(|v| {
            v.get("corpus")?
                .get("custody")?
                .as_str()
                .map(str::to_string)
        });
    let graph = has_graph(&root);
    let mut built = json!({ "graph": graph });
    add_build(
        &mut built,
        corpus,
        graph && crate::full_install::pinned(&root),
    );
    let custody_word = custody.clone().unwrap_or_else(|| "unknown".to_string());
    let mut text = format!(
        "{corpus}: {}.\ncustody: {custody_word}{}\ncurrent source snapshot: {}\n",
        if graph {
            "has an evidence graph"
        } else {
            "has no evidence graph; `ask` cannot query it"
        },
        if custody.is_none() {
            " (its recipe declares none; treat it as not public)"
        } else {
            ""
        },
        current.as_deref().unwrap_or("none recorded"),
    );
    let words = build_words(&built);
    if !words.is_empty() {
        text.push_str(&format!("to build:{words}\n"));
    }
    if kept.is_empty() {
        text.push_str("earlier snapshots kept: none\n");
    } else {
        text.push_str("earlier snapshots kept (for `ask` with `snapshot`, and `changed`):\n");
        for s in &kept {
            text.push_str(&format!("- {s}\n"));
        }
    }
    let (questions, changed) = crate::kept::counts(corpus)?;
    if questions > 0 {
        text.push_str(&format!(
            "saved answers: {questions}; {changed} changed since you last looked{}\n",
            if changed > 0 {
                " (call `changed` with this record)"
            } else {
                ""
            }
        ));
    }
    let mut state = json!({
        "corpus": corpus, "graph": graph, "checkable": checkable(&root), "custody": custody,
        "current_snapshot": current, "kept_snapshots": kept,
        "kept_questions": questions, "kept_changed": changed,
    });
    for key in ["pinned", "build", "build_note"] {
        if let Some(v) = built.get(key) {
            state[key] = v.clone();
        }
    }
    Ok((text, state))
}

fn grammar(args: &Value) -> Answered {
    let corpus = str_arg(args, "corpus")?;
    let atlas = paths::index_root(corpus).join("atlas");
    let policies = corpus_engine_atlas_reader::raw::read_atlas_ontology(&atlas)
        .map(|f| f.policies)
        .filter(|p| p.has_declarations())
        .ok_or_else(|| {
            format!("{corpus} declares no ontology, so it has nothing a typed query can ask")
        })?;
    let g = understanding_atlas::atlas_traversal::typed_prompt::query_grammar(&policies);
    let text = format!(
        "{}\n\nThe typed query's JSON schema:\n{}",
        g.documentation, g.schema
    );
    // The documentation is in the text the model reads; sending it again in
    // the structured part only doubled what a chat model has to hold.
    Ok((text, json!({ "schema": g.schema })))
}

fn ask(args: &Value, matching: understanding_atlas::atlas_traversal::typed::NameMatch) -> Answered {
    let corpus = str_arg(args, "corpus")?;
    let query = query_arg(args)?.ok_or("`query` is required")?;
    let q: TypedQuery = serde_json::from_value(query).map_err(|e| {
        format!("the query is not a typed query: {e}; call `grammar` for its schema")
    })?;
    let mut out = crate::ontology_query::query_value_asked(
        corpus,
        &q,
        args["question"].as_str().filter(|t| !t.trim().is_empty()),
        args["snapshot"].as_str(),
        matching,
    )?;
    if let Some(warning) = unverifiable(corpus, &out) {
        match out["notes"].as_array_mut() {
            Some(notes) => notes.push(json!(warning)),
            None => out["notes"] = json!([warning]),
        }
    }
    Ok((String::new(), out))
}

/// Why an answer cannot be checked, when it cannot: said in the answer itself,
/// so neither the model nor the person takes it for a checked one. Seen
/// 2026-12-04: no graph installed under the data root carried a read pin and
/// most kept no documents, so every answer from them was uncheckable while
/// looking like any other.
fn unverifiable(corpus: &str, out: &Value) -> Option<String> {
    if out["refusal"].is_string() {
        return None;
    }
    if !checkable(&paths::index_root(corpus)) {
        return Some(format!(
            "{corpus} keeps no documents here, so nothing in this answer can be reopened or checked against the record; do not present it as checked."
        ));
    }
    let rows = out["rows"].as_array().map_or(0, Vec::len);
    let tokens = out["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|r| r["cites"].as_array().into_iter().flatten())
        .filter(|c| c["token"].is_string())
        .count();
    (rows > 0 && tokens == 0).then(|| {
        "No row of this answer carries a citation token: this graph's claims are not pinned to their words (it was built before pinning), so the answer cannot be checked against the record; do not present it as checked.".to_string()
    })
}

/// What leads an `ask` result's text, for the chat model: a host that cannot
/// show the receipt page (Open WebUI 0.12.5) shows the person only what the
/// model writes, so the model is asked to pass the receipt on as it is.
const SHOW_RECEIPT: &str = "The receipt of this answer follows. Show it to the person as it is, whole and \
first in your reply, its link included (it is Markdown; the person sees nothing of this result but what you \
write). Then answer from its rows only, each sentence followed by the token of the row it rests on.";

/// An `ask` result's text: the same receipt a turn replies with
/// (`turns::receipt_text`), so the two routes read the same way.
fn ask_text(out: &Value) -> String {
    format!(
        "{SHOW_RECEIPT}\n\n{}",
        crate::turns::receipt_text(out, crate::turns::Reader::Model)
    )
}

/// What an `ask` result costs its reader: the text and the structured
/// content a host hands its model, both.
fn ask_size(out: &Value) -> usize {
    ask_text(out).len() + out.to_string().len()
}

/// A host may send the query as an object or as its JSON text.
fn query_arg(args: &Value) -> Result<Option<Value>, String> {
    match &args["query"] {
        Value::Null => Ok(None),
        Value::String(text) => serde_json::from_str(text)
            .map(Some)
            .map_err(|e| format!("`query` is not JSON: {e}")),
        other => Ok(Some(other.clone())),
    }
}

fn check(args: &Value) -> Answered {
    let corpus = str_arg(args, "corpus")?;
    let question = str_arg(args, "question")?;
    let answer = str_arg(args, "answer")?;
    let root = paths::index_root(corpus);
    if !checkable(&root) {
        return Err(format!(
            "{corpus} holds an evidence graph but not the record's documents, so no citation from it can be reopened and no answer from it can be checked; say so to the person rather than presenting the answer as checked"
        ));
    }
    let query = query_arg(args)?;
    let record = crate::answer::record_value(corpus, question, answer, query.as_ref())?;
    // The index itself is a package (answer.rs, `open_package`): the answer is
    // checked against the store it was written from, with no network.
    let mut checked = crate::answer::verify_value(&record, &paths::index_root(corpus))?;
    // Each cited document's source, kept in the receipt, so a later change of
    // its text is placed where the new text stands (map.rs).
    crate::receipts::note_sources(&mut checked);
    let faults = checked["faults"].as_u64().unwrap_or(0);
    let mut text = if faults == 0 {
        "Every sentence is held by the words it cites.\n".to_string()
    } else {
        format!("{faults} fault(s): the sentences marked FAULT are not held as written.\n")
    };
    for s in checked["sentences"].as_array().into_iter().flatten() {
        let faults: Vec<&str> = s["faults"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        text.push_str(&format!(
            "{} {}\n",
            if faults.is_empty() { "held " } else { "FAULT" },
            s["text"].as_str().unwrap_or_default()
        ));
        for f in &faults {
            text.push_str(&format!("      {f}\n"));
        }
        for c in s["cited"].as_array().into_iter().flatten() {
            if let Some(words) = c["opened"].as_str() {
                text.push_str(&format!("      cites: \"{words}\"\n"));
            }
        }
    }
    Ok((text, json!({ "record": record, "checked": checked })))
}

/// A check's structured result, as its reader needs it: the answer it was
/// handed is not handed back. The record keeps its format, corpus, question
/// and how many sentences it holds; each checked sentence keeps its faults,
/// and only a sentence with a fault keeps its text and the words its
/// citations open to. The receipt, kept before this, holds the whole.
///
/// Why: Claude Code hands its model the structured part, and in desk h11 and
/// h12 (Haiku, 2026-12-14) 12 of the 16 results it set aside as too large
/// (49 to 95 KB, the model seeing a 2 KB preview) were `check`s echoing the
/// whole answer twice, so the searcher never read its check.
fn compact_check(out: &mut Value) {
    if let Some(n) = out["record"]["sentences"].as_array().map(Vec::len) {
        out["record"]["sentences"] = json!(n);
    }
    if let Some(ss) = out["checked"]["sentences"].as_array_mut() {
        for s in ss.iter_mut() {
            let held = s["faults"].as_array().is_some_and(Vec::is_empty);
            if held {
                if let Some(o) = s.as_object_mut() {
                    o.retain(|k, _| k == "faults");
                }
            }
        }
    }
}

/// Add `why` to an answer's notes.
fn note(out: &mut Value, why: String) {
    match out["notes"].as_array_mut() {
        Some(notes) => notes.push(json!(why)),
        None => out["notes"] = json!([why]),
    }
}

/// Say in an answer's notes and in its `asked_as` each condition the query
/// writer's last attempt held and the engine dropped, because the question
/// does not ask for it (`write_query`): the answer is to the query without
/// them, and the person reads which.
fn mark_dropped(out: &mut Value, dropped: &Value) {
    let Some(dropped) = dropped.as_array().filter(|d| !d.is_empty()) else {
        return;
    };
    let words: Vec<&str> = dropped.iter().filter_map(Value::as_str).collect();
    let said = format!(
        "dropped: {}, which the question does not ask for",
        words.join("; ")
    );
    if let Some(asked) = out["asked_as"].as_str() {
        out["asked_as"] = json!(format!("{asked}; {said}"));
    }
    note(
        out,
        format!(
            "the query writer excluded what the question does not ask to exclude, twice; {said}. The answer is to the query without it."
        ),
    );
}

/// Keep the question an `ask` answered (`keep: true`): its words, the typed
/// query that was run (the host's, or the one the engine wrote), and the
/// whole answer, before it is fitted. A question asked of a past snapshot is
/// not kept: a kept question is asked of the record as each update leaves it.
fn keep_question(
    corpus: &str,
    args: &Value,
    matching: understanding_atlas::atlas_traversal::typed::NameMatch,
    out: &Value,
) -> Result<Value, String> {
    if args["snapshot"].is_string() {
        return Err(
            "it was asked of a past snapshot; a kept question is asked of the record as each update leaves it"
                .to_string(),
        );
    }
    let query = query_arg(args)?.ok_or("`query` is required")?;
    let question = args["question"]
        .as_str()
        .filter(|q| !q.trim().is_empty())
        .or(out["asked_as"].as_str())
        .unwrap_or_default();
    crate::kept::keep(
        corpus,
        question,
        &query,
        matching,
        out,
        out["receipt_url"].as_str(),
    )
}

fn changed(args: &Value) -> Answered {
    let corpus = str_arg(args, "corpus")?;
    let Some(from) = args["from"].as_str().filter(|f| !f.is_empty()) else {
        return kept_changed(corpus, args["mark_seen"] == true);
    };
    let root = paths::index_root(corpus);
    let current = corpus_index::index::history::source_snapshot(&root)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("{corpus} records no current source snapshot"))?;
    let out = crate::invalidated::invalidated(corpus, &root, from, &current)?;
    Ok((crate::invalidated::render(&out), out))
}

/// `changed` with no `from`: the kept answers of `corpus` that changed since
/// the person last looked, before and now. Marked seen only when asked
/// (`mark_seen`), and then only those listed here.
fn kept_changed(corpus: &str, mark_seen: bool) -> Answered {
    let (total, _) = crate::kept::counts(corpus)?;
    let list = crate::kept::changed_since_seen(corpus)?;
    let graph = crate::kept::graph_not_read_again(corpus)?;
    let mut text = if total == 0 {
        format!(
            "No question is kept on {corpus}. To keep one, call `ask` with `keep: true`; it then runs again after every update of the record.\n"
        )
    } else {
        format!(
            "{total} question(s) kept on {corpus}.\n{}",
            crate::kept::render_changed(corpus, &list, graph.as_deref())
        )
    };
    let mut marked = 0;
    if mark_seen && !list.is_empty() {
        let ids: Vec<String> = list
            .iter()
            .filter_map(|c| c["id"].as_str().map(str::to_string))
            .collect();
        marked = crate::kept::mark_seen(corpus, &ids)?;
        text.push_str(&format!(
            "\nMarked seen: {marked}. A later change is compared with these answers.\n"
        ));
    } else if !list.is_empty() {
        text.push_str(
            "\nThese stay listed until they are marked seen (`changed` with `mark_seen: true`).\n",
        );
    }
    Ok((
        text,
        json!({
            "corpus": corpus, "kept": total, "kept_changed": list,
            "graph_not_read_again": graph, "marked_seen": marked,
        }),
    ))
}

/// The query writer `--query-*` names. `--query-consent` releases the
/// question and the grammar to a host off this machine, up to that custody;
/// without it the client refuses such a host at the egress boundary.
fn query_writer(model: &str, base: &str, consent: Option<&str>) -> Result<QueryWriter, String> {
    let consent = consent
        .map(|c| {
            c.parse::<sovereign_contracts::types::Custody>()
                .map_err(|e| format!("--query-consent `{c}`: {e}"))
                .map(|floor| sovereign_contracts::egress::ConsentGrant {
                    run_id: "ceek-enrich-mcp".to_string(),
                    granted_at_unix: chrono::Utc::now().timestamp(),
                    release_floor: floor,
                })
        })
        .transpose()?;
    let client = sovereign_enrichment_build::inference_client::DaemonInferenceClient::new(
        base, model, "unused",
    )
    .map_err(|e| format!("the query model client: {e}"))?
    .with_consent(consent);
    Ok(QueryWriter {
        client,
        model: model.to_string(),
    })
}

/// `ceek-enrich mcp`.
/// The usage of `ceek-enrich ask`.
pub const ASK_USAGE: &str = "usage: ceek-enrich ask <record> <question...> [--json]\n\
       ceek-enrich ask <record> --query '<typed query JSON>' [--json]\n\
  options: [--models <file>] [--query-model <id> --query-base-url <url> [--query-consent <custody>]] [--name-match exact|loose]";

pub const TOOL_USAGE: &str = "usage: ceek-enrich tool <name> ['<arguments JSON>'] [--json] [--corpus <id>]...\n\
  runs one of the door's tools (corpora, documents, read, check, ...; `tool list` names them) from the\n\
  shell, as a chat app calls it, with no model: its text, or with --json its structured result";

/// `ceek-enrich tool`: one call of one of the door's tools from a shell, a
/// script or an agent with no MCP client. The tools that need no model
/// (`corpora`, `documents`, `read`, `check`, `changed`, ...) answer exactly
/// as they answer a chat app, so a question asked once through a chat app
/// can be written down as its calls and run again by anyone (the tutorial's
/// chapters are such calls). A `check` keeps its receipt in the data root
/// (named by its file), so the map draws it as it draws a chat app's.
/// Exit 1 when the tool refuses, 2 on a usage error.
pub async fn tool_cli(args: &[String]) -> i32 {
    let (mut json_out, mut only, mut words) = (false, Vec::new(), Vec::new());
    let mut i = 0;
    while i < args.len() {
        match (args[i].as_str(), args.get(i + 1)) {
            ("--json", _) => json_out = true,
            ("--corpus", Some(v)) => {
                only.push(v.clone());
                i += 1;
            }
            ("-h" | "--help", _) => {
                println!("{TOOL_USAGE}");
                return 0;
            }
            (flag, _) if flag.starts_with("--") => {
                eprintln!("error: `{flag}` is not a tool option, or needs a value\n{TOOL_USAGE}");
                return 2;
            }
            (word, _) => words.push(word.to_string()),
        }
        i += 1;
    }
    let (name, arguments) = match words.as_slice() {
        [name] => (name.clone(), json!({})),
        [name, a] => match serde_json::from_str::<Value>(a) {
            Ok(v) if v.is_object() => (name.clone(), v),
            Ok(_) => {
                eprintln!("error: the arguments are a JSON object\n{TOOL_USAGE}");
                return 2;
            }
            Err(e) => {
                eprintln!("error: the arguments are not JSON: {e}\n{TOOL_USAGE}");
                return 2;
            }
        },
        _ => {
            eprintln!("{TOOL_USAGE}");
            return 2;
        }
    };
    let door = Door {
        only: (!only.is_empty()).then_some(only),
        writer: None,
        result_budget: DEFAULT_RESULT_BUDGET,
        name_match: understanding_atlas::atlas_traversal::typed::NameMatch::default(),
        receipts: Some(Arc::new(Receipts::on_disk(Receipts::default_dir()))),
        research: None,
        meaning: None,
        notebook: Vec::new(),
    };
    if name == "list" {
        for t in door
            .list(&McpRequestContext::default())
            .as_array()
            .into_iter()
            .flatten()
        {
            println!("{}", t["name"].as_str().unwrap_or_default());
        }
        return 0;
    }
    match door
        .call(&name, &arguments, &McpRequestContext::default())
        .await
    {
        None => {
            eprintln!("error: the door has no tool `{name}` (`tool list` names them)");
            2
        }
        Some(o) if o.is_error => {
            eprintln!("refused: {}", o.text);
            1
        }
        Some(o) => {
            match (&o.structured, json_out) {
                (Some(out), true) => println!(
                    "{}",
                    serde_json::to_string_pretty(out).unwrap_or_else(|_| out.to_string())
                ),
                _ => println!("{}", o.text),
            }
            0
        }
    }
}

/// `ceek-enrich ask`: one question to one installed record, from a shell or
/// an agent with no chat app, answered by the door's own `ask` (the engine
/// writes the query with the query model, from the flags or the models
/// file's `[query]`, or runs the one given with `--query`). The receipt text
/// a chat app would show is printed; `--json` prints the structured result.
/// Exit 1 when the engine refuses, 2 on a usage error.
pub async fn ask_cli(args: &[String]) -> i32 {
    let mut json_out = false;
    let mut words: Vec<String> = Vec::new();
    let mut query: Option<String> = None;
    let mut models: Option<String> = None;
    let (mut query_model, mut query_base, mut query_consent) = (None, None, None);
    let mut name_match = understanding_atlas::atlas_traversal::typed::NameMatch::default();
    let mut i = 0;
    while i < args.len() {
        let value = args.get(i + 1).cloned();
        match (args[i].as_str(), value) {
            ("--json", _) => json_out = true,
            ("--query", Some(v)) => {
                query = Some(v);
                i += 1;
            }
            ("--models", Some(v)) => {
                models = Some(v);
                i += 1;
            }
            ("--query-model", Some(v)) => {
                query_model = Some(v);
                i += 1;
            }
            ("--query-base-url", Some(v)) => {
                query_base = Some(v);
                i += 1;
            }
            ("--query-consent", Some(v)) => {
                query_consent = Some(v);
                i += 1;
            }
            ("--name-match", Some(v)) => {
                match crate::ontology_query::name_match(&v) {
                    Ok(m) => name_match = m,
                    Err(e) => {
                        eprintln!("error: {e}");
                        return 2;
                    }
                }
                i += 1;
            }
            (flag, _) if flag.starts_with("--") => {
                eprintln!("error: `{flag}` is not an ask option, or needs a value\n{ASK_USAGE}");
                return 2;
            }
            (word, _) => words.push(word.to_string()),
        }
        i += 1;
    }
    let Some((corpus, question)) = words.split_first() else {
        eprintln!("{ASK_USAGE}");
        return 2;
    };
    let question = question.join(" ");
    if question.is_empty() == query.is_none() {
        eprintln!("error: give a question or --query, one of the two\n{ASK_USAGE}");
        return 2;
    }
    let index = paths::index_root(corpus);
    // A record with no graph is answered from its passages (`ask_text`).
    let from_passages = !has_graph(&index);
    if from_passages && !index.join("_corpus_meta.json").is_file() {
        eprintln!(
            "error: no record `{corpus}` is installed under {} \
             (`ceek-enrich guide` lists the installed ones and says how to add one)",
            paths::indexes_dir().display()
        );
        return 1;
    }
    if from_passages && query.is_some() {
        eprintln!(
            "error: `{corpus}` has no graph, so there is nothing a typed query can ask; ask it in words"
        );
        return 2;
    }
    let mut args = json!({ "corpus": corpus, "budget": u64::MAX });
    let mut writer = None;
    if let Some(q) = &query {
        match serde_json::from_str::<Value>(q) {
            Ok(v) => args["query"] = v,
            Err(e) => {
                eprintln!("error: --query is not JSON: {e}");
                return 2;
            }
        }
    } else {
        args["question"] = json!(question);
        let (model, base) = match (query_model, query_base) {
            (Some(m), Some(b)) => (m, b),
            (None, None) => {
                let view = match crate::full_install::models_view(models.as_deref()) {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!("error: {e}");
                        return 2;
                    }
                };
                match view.query {
                    (Some(m), Some(b)) => (m, b),
                    _ => {
                        let file = view.path.map_or_else(
                            || "a models file".to_string(),
                            |p| p.display().to_string(),
                        );
                        eprintln!(
                            "error: no query model to turn the question into a query: set `model` and \
                             `base_url` under [query] in {file}, pass --query-model and --query-base-url, \
                             or give the typed query with --query"
                        );
                        return 2;
                    }
                }
            }
            // Half a writer is not a writer: neither is defaulted (rule 8).
            _ => {
                eprintln!("error: --query-model and --query-base-url go together\n{ASK_USAGE}");
                return 2;
            }
        };
        match query_writer(&model, &base, query_consent.as_deref()) {
            Ok(w) => writer = Some(Arc::new(w)),
            Err(e) => {
                eprintln!("error: {e}");
                return 2;
            }
        }
    }
    if let (true, Some(writer)) = (from_passages, &writer) {
        return ask_passages(
            corpus,
            &index,
            &question,
            writer,
            models.as_deref(),
            json_out,
        )
        .await;
    }
    let door = Door {
        only: Some(vec![corpus.clone()]),
        writer,
        result_budget: DEFAULT_RESULT_BUDGET,
        name_match,
        receipts: None,
        research: None,
        meaning: None,
        notebook: Vec::new(),
    };
    match door.call("ask", &args, &McpRequestContext::default()).await {
        None => {
            eprintln!("error: the door has no `ask`");
            1
        }
        Some(o) if o.is_error => {
            eprintln!("refused: {}", o.text);
            1
        }
        Some(o) => {
            match (&o.structured, json_out) {
                (Some(out), true) => println!(
                    "{}",
                    serde_json::to_string_pretty(out).unwrap_or_else(|_| out.to_string())
                ),
                (Some(out), false) => {
                    println!(
                        "{}",
                        crate::turns::receipt_text(out, crate::turns::Reader::Person)
                    )
                }
                (None, _) => println!("{}", o.text),
            }
            0
        }
    }
}

/// [`ask_cli`] of a record with no graph: `ask_text` over its passages,
/// searched by meaning too when `[embed]` names the model it was indexed with.
async fn ask_passages(
    corpus: &str,
    index: &Path,
    question: &str,
    writer: &QueryWriter,
    models: Option<&str>,
    json_out: bool,
) -> i32 {
    let (embedder, why_none) = passage_embedder(index, models);
    let answered = crate::ask_text::answer(
        corpus,
        index,
        question,
        &writer.model,
        &writer.client,
        embedder.as_ref(),
    )
    .await;
    match answered {
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
        Ok(mut out) => {
            if let Some(why) = why_none {
                note(&mut out, why);
            }
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&out).unwrap_or_else(|_| out.to_string())
                );
            } else {
                print!("{}", crate::ask_text::text(&out));
            }
            0
        }
    }
}

/// The embedder a record's passages are searched with, or why there is none.
/// Only the model that made the record's vectors can search them: another's
/// numbers mean something else.
fn passage_embedder(
    index: &Path,
    models: Option<&str>,
) -> (Option<crate::meaning::Embedder>, Option<String>) {
    let (Some(model), Some(base)) = (match crate::full_install::models_view(models) {
        Ok(view) => view.embed,
        Err(e) => return (None, Some(e)),
    }) else {
        return (None, None);
    };
    let made_with = std::fs::read_to_string(index.join("_corpus_meta.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|m| m["embedding_model"].as_str().map(str::to_string));
    if made_with.as_deref() != Some(model.as_str()) {
        return (
            None,
            Some(format!(
                "[embed] names {model}, and this record's vectors were made with {}.",
                made_with.as_deref().unwrap_or("a model it does not name")
            )),
        );
    }
    match crate::meaning::Embedder::new(&model, &base) {
        Ok(e) => (Some(e), None),
        Err(e) => (None, Some(e)),
    }
}

pub async fn run(args: &[String]) -> i32 {
    let mut listen = DEFAULT_LISTEN.to_string();
    let mut stdio = false;
    let mut token_file: Option<std::path::PathBuf> = None;
    let mut result_budget = DEFAULT_RESULT_BUDGET;
    let mut name_match = understanding_atlas::atlas_traversal::typed::NameMatch::default();
    let mut only: Vec<String> = Vec::new();
    let (mut query_model, mut query_base, mut query_consent) = (None, None, None);
    let (mut research_model, mut research_base): (Option<String>, Option<String>) = (None, None);
    let mut research_embed: Option<String> = None;
    let (mut embed_model, mut embed_base): (Option<String>, Option<String>) = (None, None);
    let mut notebook: Vec<std::path::PathBuf> = Vec::new();
    let mut models: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match (args[i].as_str(), args.get(i + 1)) {
            ("--stdio", _) => stdio = true,
            ("--models", Some(v)) => {
                models = Some(v.clone());
                i += 1;
            }
            ("--research-model", Some(v)) => {
                research_model = Some(v.clone());
                i += 1;
            }
            ("--research-base-url", Some(v)) => {
                research_base = Some(v.clone());
                i += 1;
            }
            ("--notebook", Some(v)) => {
                notebook.push(std::path::PathBuf::from(v));
                i += 1;
            }
            ("--embed-model", Some(v)) => {
                embed_model = Some(v.clone());
                i += 1;
            }
            ("--embed-base-url", Some(v)) => {
                embed_base = Some(v.clone());
                i += 1;
            }
            ("--research-embed-base-url", Some(v)) => {
                research_embed = Some(v.clone());
                i += 1;
            }
            ("--query-model", Some(v)) => {
                query_model = Some(v.clone());
                i += 1;
            }
            ("--query-base-url", Some(v)) => {
                query_base = Some(v.clone());
                i += 1;
            }
            ("--query-consent", Some(v)) => {
                query_consent = Some(v.clone());
                i += 1;
            }
            ("--listen", Some(v)) => {
                listen = v.clone();
                i += 1;
            }
            ("--result-budget", Some(v)) => {
                match v.parse::<u64>() {
                    Ok(n) if n > 0 => result_budget = n,
                    _ => {
                        eprintln!(
                            "error: --result-budget `{v}` is not a positive number of tokens"
                        );
                        return 2;
                    }
                }
                i += 1;
            }
            ("--name-match", Some(v)) => {
                match crate::ontology_query::name_match(v) {
                    Ok(m) => name_match = m,
                    Err(e) => {
                        eprintln!("error: {e}");
                        return 2;
                    }
                }
                i += 1;
            }
            ("--token-file", Some(v)) => {
                token_file = Some(std::path::PathBuf::from(v));
                i += 1;
            }
            ("--corpus", Some(v)) => {
                only.extend(
                    v.split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from),
                );
                i += 1;
            }
            _ => {
                eprintln!("{USAGE}");
                return 2;
            }
        }
        i += 1;
    }
    for c in &only {
        if !paths::index_root(c).is_dir() {
            eprintln!(
                "error: no corpus `{c}` is installed under {}",
                paths::indexes_dir().display()
            );
            return 1;
        }
    }
    // The config file supplies what no flag gives: [query], [research] and
    // [search]. A flag outranks its section.
    let view = match crate::full_install::models_view(models.as_deref()) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };
    let (query_model, query_base) = match (query_model, query_base) {
        (None, None) => view.query.clone(),
        given => given,
    };
    let writer = match (query_model, query_base) {
        (None, None) => None,
        (Some(model), Some(base)) => match query_writer(&model, &base, query_consent.as_deref()) {
            Ok(w) => Some(Arc::new(w)),
            Err(e) => {
                eprintln!("error: {e}");
                return 2;
            }
        },
        // Half a writer is not a writer: neither is defaulted (rule 8).
        _ => {
            eprintln!("error: --query-model and --query-base-url go together\n{USAGE}");
            return 2;
        }
    };
    let meaning = match (embed_model, embed_base) {
        (None, None) => None,
        (Some(model), Some(base)) => match crate::meaning::Embedder::new(&model, &base) {
            Ok(e) => Some(Arc::new(e)),
            Err(e) => {
                eprintln!("error: {e}");
                return 2;
            }
        },
        _ => {
            eprintln!("error: --embed-model and --embed-base-url go together\n{USAGE}");
            return 2;
        }
    };
    if research_embed.is_some() && research_model.is_none() {
        eprintln!(
            "error: --research-embed-base-url needs --research-model and --research-base-url\n{USAGE}"
        );
        return 2;
    }
    let research_flags = research_model.is_some() || research_base.is_some();
    if research_model.is_some() != research_base.is_some() {
        eprintln!("error: --research-model and --research-base-url go together\n{USAGE}");
        return 2;
    }
    let research = match crate::research::settings_from(
        &view,
        research_model,
        research_base,
        research_embed.clone(),
        None,
    ) {
        Ok(Some(settings)) => Some((Arc::new(crate::research::Tasks::default()), settings)),
        Ok(None) => None,
        Err(e) if research_flags => {
            eprintln!("error: {e}");
            return 2;
        }
        // Research is the door's one optional tool: a config section that
        // cannot be used is named, and the door serves without it.
        Err(e) => {
            eprintln!(
                "ceek-enrich mcp: research is off: the config file's [research] cannot be used: {e}"
            );
            None
        }
    };
    // A receipt link names this machine's loopback even when the door listens on
    // every address: it is opened by the person's browser, on this machine.
    let receipts = if stdio {
        Some(Arc::new(Receipts::on_disk(Receipts::default_dir())))
    } else {
        listen.parse::<SocketAddr>().ok().map(|a| {
            let host = if a.ip().is_unspecified() {
                SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, a.port()))
            } else {
                a
            };
            Arc::new(Receipts::new(
                format!("http://{host}"),
                Receipts::default_dir(),
            ))
        })
    };
    let door = Door {
        only: (!only.is_empty()).then_some(only),
        writer,
        result_budget,
        name_match,
        receipts,
        research,
        meaning,
        notebook,
    };
    let handler = DoorHandler {
        inner: McpDispatcher::new("ceek-enrich", env!("CARGO_PKG_VERSION"), door.clone(), ()),
    };
    if stdio {
        return match serve_stdio(&handler).await {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("error: stdio: {e}");
                1
            }
        };
    }
    let addr: SocketAddr = match listen.parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: --listen `{listen}`: {e}");
            return 2;
        }
    };
    let token = match &token_file {
        None => None,
        Some(file) => match crate::door_access::load_or_create(file) {
            Ok((token, made)) => {
                if made {
                    eprintln!(
                        "ceek-enrich mcp: wrote a new token to {} (give it to the chat app as its bearer key)",
                        file.display()
                    );
                }
                Some(Arc::new(token))
            }
            Err(e) => {
                eprintln!("error: {e}");
                return 2;
            }
        },
    };
    // Off loopback any process that can reach the address can reach the door;
    // only the token tells them apart, so there is no door there without one.
    if !addr.ip().is_loopback() && token.is_none() {
        eprintln!(
            "error: --listen {addr} is reachable from other than this machine's processes; \
             give --token-file <path> so the door can tell who may use it"
        );
        return 2;
    }
    let receipts_dir = door
        .receipts
        .as_ref()
        .map_or_else(|| "(none)".to_string(), |r| r.dir().display().to_string());
    let app =
        host_kit::mcp::http::routes(Arc::new(handler), host_kit::mcp::http::McpNotifier::new())
            .route(
                "/receipt",
                axum::routing::get(|| async { axum::response::Html(RECEIPT_HTML) }),
            )
            .merge(
                axum::Router::new()
                    .route("/receipt/{id}", axum::routing::get(receipt_page))
                    .with_state(door.clone()),
            )
            .merge(crate::map::routes(door.clone()))
            .merge(crate::turns::routes(door))
            .layer(axum::middleware::from_fn_with_state(
                token.clone(),
                crate::door_access::guard,
            ));
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("error: bind {addr}: {e}");
            return 1;
        }
    };
    eprintln!(
        "ceek-enrich mcp: serving http://{addr}/mcp (explore: http://{addr}/explore, map: http://{addr}/map, receipt: http://{addr}/receipt) over {}, receipts kept in {}{}",
        paths::indexes_dir().display(),
        receipts_dir,
        match &token {
            Some(t) => format!(
                "; other than this machine's processes need the token in {}",
                t.file.display()
            ),
            None => "; this machine's processes only".to_string(),
        }
    );
    match axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("error: serve: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use corpus_engine::enrichment::pipeline::ChatPrompt;
    use std::sync::{Arc, Mutex};

    const TWIN: &str = r#"{"target_type":"coin","relations":[
        {"relation":"coin.mint","other_type":"mint","other_name":"London","negate":false},
        {"relation":"coin.mint","other_type":"mint","other_name":"London","negate":true}]}"#;
    const FIXED: &str = r#"{"target_type":"coin","relations":[
        {"relation":"coin.mint","other_type":"mint","other_name":"London","negate":false}]}"#;

    fn prompt() -> ChatPrompt {
        ChatPrompt {
            system: "sys".into(),
            user: "grammar\n\nQuestion: which coins were struck at London?".into(),
            response_schema: None,
            response_schema_name: None,
            phase_id: None,
            max_output_tokens: None,
            temperature: None,
            thinking_tokens: None,
        }
    }

    /// A fixture model that answers from `replies` in turn and keeps every
    /// prompt it was sent.
    async fn written(replies: &[&str]) -> (Result<Written, String>, Vec<ChatPrompt>) {
        written_over(QUESTION, replies, |_| None).await
    }

    /// [`written`] over a fixture store whose word on a query's sides is
    /// `sides`'s.
    async fn written_over(
        question: &str,
        replies: &[&str],
        sides: fn(&TypedQuery) -> Option<String>,
    ) -> (Result<Written, String>, Vec<ChatPrompt>) {
        written_read(question, replies, sides, |_| Ok(Vec::new())).await
    }

    /// [`written_over`] with `values` the door's reading of listed values by
    /// meaning.
    async fn written_read(
        question: &str,
        replies: &[&str],
        sides: fn(&TypedQuery) -> Option<String>,
        values: fn(&TypedQuery) -> Unmeant,
    ) -> (Result<Written, String>, Vec<ChatPrompt>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let replies: Vec<String> = replies.iter().map(|s| s.to_string()).collect();
        let out = write_query(
            prompt(),
            question,
            &["kinship".to_string(), "attribution".to_string()],
            "fixture-model",
            |p| {
                let seen = seen.clone();
                let reply = replies[seen.lock().unwrap().len()].clone();
                async move {
                    seen.lock().unwrap().push(p);
                    Ok(reply)
                }
            },
            |q| async move { sides(&q) },
            |q| async move { values(&q) },
        )
        .await;
        let seen = seen.lock().unwrap().clone();
        (out, seen)
    }

    fn tq(v: Value) -> TypedQuery {
        serde_json::from_value(v).unwrap()
    }

    const MARRY: &str = "Whom did Fyodor Pavlovitch marry?";
    const SONS: &str = "Who are the sons of Fyodor Pavlovitch?";
    const SONS_RIGHT: &str = r#"{"target_type":"character","relations":[
        {"relation":"kinship.subject","other_type":"kinship","where":{
          "filters":[{"attribute":"tie","op":"eq","value":"son of","negate":false,"asked_by":"sons of"}],
          "relations":[{"relation":"kinship.relative","other_type":"character","other_name":"Fyodor Pavlovitch"}]}}]}"#;
    const SONS_NAMED_SON: &str = r#"{"target_type":"character","filters":[
        {"attribute":"name","op":"contains","value":"son","negate":false,"asked_by":"sons"}],"relations":[
        {"relation":"kinship.subject","other_type":"kinship","where":{
          "filters":[{"attribute":"tie","op":"eq","value":"son of","negate":false,"asked_by":"sons of"}],
          "relations":[{"relation":"kinship.relative","other_type":"character","other_name":"Fyodor Pavlovitch"}]}}]}"#;
    const SONS_NAMED_FATHER: &str = r#"{"target_type":"character","filters":[
        {"attribute":"name","op":"eq","value":"Fyodor Pavlovitch","negate":false,"asked_by":"Fyodor Pavlovitch"}],"relations":[
        {"relation":"kinship.subject","other_type":"kinship","where":{
          "filters":[{"attribute":"tie","op":"eq","value":"son of","negate":false,"asked_by":"sons of"}],
          "relations":[{"relation":"kinship.relative","other_type":"character","other_name":"Fyodor Pavlovitch"}]}}]}"#;
    const SONS_NAMED_STATEMENT: &str = r#"{"target_type":"character","relations":[
        {"relation":"kinship.subject","other_type":"kinship","other_name":"Fyodor Pavlovitch","where":{
          "filters":[{"attribute":"tie","op":"eq","value":"son of","negate":false,"asked_by":"sons of"}],
          "relations":[]}}]}"#;
    const SONS_UNCITED: &str = r#"{"target_type":"character","relations":[
        {"relation":"kinship.subject","other_type":"kinship","where":{
          "filters":[{"attribute":"tie","op":"eq","value":"son of","negate":false}],
          "relations":[{"relation":"kinship.relative","other_type":"character","other_name":"Fyodor Pavlovitch"}]}}]}"#;

    const PAINE: &str = "What positions does Paine take on monarchy?";
    const PAINE_TAKE: &str = r#"{"target_type":"position","filters":[
        {"attribute":"stance","op":"eq","value":"advocates","negate":false,"asked_by":"take"}],"relations":[
        {"relation":"position.subject","other_type":"person","other_name":"Paine"},
        {"relation":"position.idea","other_type":"idea","other_name":"monarchy"}]}"#;
    const PAINE_ANY: &str = r#"{"target_type":"position","relations":[
        {"relation":"position.subject","other_type":"person","other_name":"Paine"},
        {"relation":"position.idea","other_type":"idea","other_name":"monarchy"}]}"#;

    /// The door's reading by meaning, as a fixture: "take" does not mean
    /// 'advocates'.
    fn take_is_not_advocates(q: &TypedQuery) -> Unmeant {
        Ok(q.filters_on()
            .into_iter()
            .filter(|(_, f, _)| f.asked_by.as_deref() == Some("take"))
            .map(|(on, f, words)| {
                (
                    on,
                    f,
                    words,
                    "\"take\" does not mean 'advocates'".to_string(),
                    "which does not mean it",
                )
            })
            .collect())
    }

    const CHALMERS: &str = "What views does Chalmers hold?";
    const CHALMERS_HOLDS: &str = r#"{"target_type":"view","filters":[
        {"attribute":"stance","op":"eq","value":"holds","negate":false,"asked_by":"hold"}],"relations":[
        {"relation":"view.subject","other_type":"person","other_name":"Chalmers"}]}"#;
    const CHALMERS_ANY: &str = r#"{"target_type":"view","relations":[
        {"relation":"view.subject","other_type":"person","other_name":"Chalmers"}]}"#;

    /// The door's structural read of the question's own verb, over a
    /// sep-consciousness-doc-shaped ontology.
    fn chalmers_verb(q: &TypedQuery) -> Unmeant {
        let policies =
            serde_json::from_value::<understanding_vocab::ontology::decl::OntologyV1>(json!({ "types": [
                { "name": "person", "kind": "entity" },
                { "name": "theory", "kind": "entity" },
                { "name": "view", "kind": "claim", "force": "assertive", "subject": "person",
                  "attributes": [{ "name": "theory", "type": "ref", "of": "theory" },
                                 { "name": "stance", "type": "text", "values": ["holds", "rejects"] }] },
            ]}))
            .unwrap()
            .into_policies();
        Ok(crate::meaning::question_verb_values(q, &policies, CHALMERS)
            .into_iter()
            .map(|(on, f, w, why)| (on, f, w, why, "the question's own verb"))
            .collect())
    }

    /// A listed value of the asked statements cited by the verb that makes
    /// them their subject's is refused and retried with the reason;
    /// repeated, it is dropped and named. ("What views does Chalmers hold?"
    /// was answered with 4 of his 16 views, sep-consciousness-doc,
    /// 2026-12-07.)
    #[tokio::test]
    async fn a_value_cited_by_the_questions_own_verb_is_retried_then_dropped() {
        let (out, seen) = written_read(
            CHALMERS,
            &[CHALMERS_HOLDS, CHALMERS_ANY],
            |_| None,
            chalmers_verb,
        )
        .await;
        let (query, calls, not_run, dropped) = out.unwrap();
        assert_eq!((calls, not_run.len()), (2, 1));
        assert!(dropped.is_empty());
        assert!(
            seen[1].user.contains("\"hold\" is the question's own verb"),
            "{}",
            seen[1].user
        );
        assert_eq!(tq(query), tq(serde_json::from_str(CHALMERS_ANY).unwrap()));

        let (out, _) = written_read(
            CHALMERS,
            &[CHALMERS_HOLDS, CHALMERS_HOLDS],
            |_| None,
            chalmers_verb,
        )
        .await;
        let (query, _, _, dropped) = out.unwrap();
        assert_eq!(
            dropped,
            vec!["with stance 'holds' (asked by \"hold\", the question's own verb)".to_string()]
        );
        assert_eq!(tq(query), tq(serde_json::from_str(CHALMERS_ANY).unwrap()));
    }

    /// A listed value cited by words that do not mean it is refused and
    /// retried with the reason; repeated, it is dropped and named, and the
    /// rest of the query runs. Why: "What positions does Paine take on
    /// monarchy?" was written with stance 'advocates' cited by "take", and
    /// Paine, who opposes monarchy, came back `searched, not found`
    /// (common-sense-doc, 2026-12-07).
    #[tokio::test]
    async fn a_listed_value_cited_by_words_that_do_not_mean_it_is_retried_then_dropped() {
        let (out, seen) = written_read(
            PAINE,
            &[PAINE_TAKE, PAINE_ANY],
            |_| None,
            take_is_not_advocates,
        )
        .await;
        let (query, calls, not_run, dropped) = out.unwrap();
        assert_eq!((calls, not_run.len()), (2, 1));
        assert!(dropped.is_empty());
        assert!(seen[1].user.contains("\"take\" does not mean 'advocates'"));
        assert_eq!(tq(query), tq(serde_json::from_str(PAINE_ANY).unwrap()));

        let (out, _) = written_read(
            PAINE,
            &[PAINE_TAKE, PAINE_TAKE],
            |_| None,
            take_is_not_advocates,
        )
        .await;
        let (query, calls, not_run, dropped) = out.unwrap();
        assert_eq!((calls, not_run.len()), (2, 2));
        assert_eq!(
            dropped,
            vec!["with stance 'advocates' (asked by \"take\", which does not mean it)".to_string()]
        );
        assert_eq!(tq(query), tq(serde_json::from_str(PAINE_ANY).unwrap()));

        // Not read by meaning: run, and said.
        let (out, _) = written_read(
            PAINE,
            &[PAINE_TAKE],
            |_| None,
            |_| Err("this door reads no meaning (`--embed-model`)".to_string()),
        )
        .await;
        let (_, calls, not_run, _) = out.unwrap();
        assert_eq!((calls, not_run.len()), (1, 1));
        assert!(
            not_run[0]["why"]
                .as_str()
                .unwrap()
                .contains("not read by meaning")
        );
    }

    /// A name the question does not hold, a name on the target that the
    /// query also joins it to, and a name on a statement are refused and
    /// retried; repeated, they are dropped and named. A value filter that
    /// cites no words of the question is refused and retried, and repeated
    /// it runs as written: taking out "tie 'son of'" would answer every kin.
    /// (brothers-karamazov-book-1-doc, 2026-12-07: "sons of" written with a
    /// target `name contains 'son'` or `name eq 'Fyodor Pavlovitch'` came back
    /// `searched, not found`.)
    #[tokio::test]
    async fn a_name_or_value_the_question_does_not_ask_for_is_retried_then_dropped() {
        for stray in [
            SONS_NAMED_SON,
            SONS_NAMED_FATHER,
            SONS_NAMED_STATEMENT,
            SONS_UNCITED,
        ] {
            let (out, seen) = written_over(SONS, &[stray, SONS_RIGHT], |_| None).await;
            let (query, calls, not_run, dropped) = out.unwrap();
            assert_eq!((calls, not_run.len()), (2, 1), "{stray}");
            assert!(dropped.is_empty());
            assert_eq!(query, serde_json::from_str::<Value>(SONS_RIGHT).unwrap());
            assert!(seen[1].user.contains("query_invalid"), "{}", seen[1].user);
        }
        let (out, seen) = written_over(SONS, &[SONS_NAMED_SON, SONS_RIGHT], |_| None).await;
        out.unwrap();
        assert!(
            seen[1].user.contains("the question does not name 'son'"),
            "{}",
            seen[1].user
        );
        let (out, seen) = written_over(SONS, &[SONS_NAMED_STATEMENT, SONS_RIGHT], |_| None).await;
        out.unwrap();
        assert!(
            seen[1]
                .user
                .contains("a kinship is a statement, which has no name"),
            "{}",
            seen[1].user
        );

        // Repeated: the name is taken out, and said.
        let (out, _) = written_over(SONS, &[SONS_NAMED_SON, SONS_NAMED_SON], |_| None).await;
        let (query, _, _, dropped) = out.unwrap();
        assert_eq!(tq(query), tq(serde_json::from_str(SONS_RIGHT).unwrap()));
        assert_eq!(dropped, vec!["whose name contains 'son'".to_string()]);
        let (out, _) = written_over(SONS, &[SONS_NAMED_FATHER, SONS_NAMED_FATHER], |_| None).await;
        let (query, _, _, dropped) = out.unwrap();
        assert_eq!(tq(query), tq(serde_json::from_str(SONS_RIGHT).unwrap()));
        assert_eq!(dropped, vec!["named 'Fyodor Pavlovitch'".to_string()]);
        let (out, _) = written_over(SONS, &[SONS_NAMED_STATEMENT, SONS_NAMED_STATEMENT], |_| {
            None
        })
        .await;
        let (query, _, _, dropped) = out.unwrap();
        assert!(query["relations"][0]["other_name"].is_null(), "{query}");
        assert_eq!(dropped.len(), 1);
        // An uncited value filter repeated runs as written.
        let (out, _) = written_over(SONS, &[SONS_UNCITED, SONS_UNCITED], |_| None).await;
        let (query, calls, not_run, dropped) = out.unwrap();
        assert_eq!((calls, not_run.len()), (2, 2));
        assert!(dropped.is_empty());
        assert_eq!(query, serde_json::from_str::<Value>(SONS_UNCITED).unwrap());
        // A query that cites what it asks for runs at once.
        let (out, seen) = written_over(SONS, &[SONS_RIGHT], |_| None).await;
        assert_eq!((out.unwrap().1, seen.len()), (1, 1));
    }

    const WIFE_WRONG: &str = r#"{"target_type":"character","relations":[
        {"relation":"kinship.relative","other_type":"kinship","where":{
          "filters":[{"attribute":"tie","op":"eq","value":"wife of","negate":false,"asked_by":"marry"}],
          "relations":[{"relation":"kinship.subject","other_type":"character","other_name":"Fyodor Pavlovitch"}]}}]}"#;
    const WIFE_RIGHT: &str = r#"{"target_type":"character","relations":[
        {"relation":"kinship.subject","other_type":"kinship","where":{
          "filters":[{"attribute":"tie","op":"eq","value":"wife of","negate":false,"asked_by":"marry"}],
          "relations":[{"relation":"kinship.relative","other_type":"character","other_name":"Fyodor Pavlovitch"}]}}]}"#;

    /// The fixture store: a query with Fyodor Pavlovitch as the `subject`
    /// matches nothing and its swap matches two wives.
    fn wives(q: &TypedQuery) -> Option<String> {
        (q.relations[0].relation == "kinship.relative").then(|| {
            let (_, words) = &q.sides_swapped()[0];
            format!("{words}. The store holds no record the query asks for; swapped, it holds 2 (Adelaïda Ivanovna, Sofia Ivanovna).")
        })
    }

    /// A query that matches nothing while its two-party statement read the
    /// other way round matches records is written again, the model shown
    /// both readings; the writer decides, and its last attempt runs as
    /// written even when the store would say the same again
    /// (brothers-karamazov-book-1-doc, 2026-12-07: "Whom did Fyodor
    /// Pavlovitch marry?" written with him as the wife, 3 of 3 asks).
    #[tokio::test]
    async fn a_statement_written_the_wrong_way_round_is_retried_with_both_readings() {
        let (out, seen) = written_over(MARRY, &[WIFE_WRONG, WIFE_RIGHT], wives).await;
        let (query, calls, not_run, dropped) = out.unwrap();
        assert_eq!((calls, not_run.len()), (2, 1));
        assert!(dropped.is_empty());
        assert_eq!(query, serde_json::from_str::<Value>(WIFE_RIGHT).unwrap());
        assert_eq!(not_run[0]["query"], WIFE_WRONG.trim());
        let retry = &seen[1].user;
        assert!(
            retry.contains("It was not run: matched nothing as written"),
            "{retry}"
        );
        assert!(
            retry.contains("the `relative` of a kinship (with tie 'wife of') whose `subject` is the character named 'Fyodor Pavlovitch'"),
            "{retry}"
        );
        assert!(
            retry.contains("swapped, it holds 2 (Adelaïda Ivanovna"),
            "{retry}"
        );

        // Kept on the retry: run as written, the store's word in `not_run`.
        let (out, seen) = written_over(MARRY, &[WIFE_WRONG, WIFE_WRONG], wives).await;
        let (query, calls, not_run, _) = out.unwrap();
        assert_eq!((calls, seen.len(), not_run.len()), (2, 2, 1));
        assert_eq!(query, serde_json::from_str::<Value>(WIFE_WRONG).unwrap());

        // A query that matches is never held back.
        let (out, seen) = written_over(MARRY, &[WIFE_RIGHT], wives).await;
        assert_eq!((out.unwrap().1, seen.len()), (1, 1));
    }

    /// A query the engine refuses by its form is written again with the
    /// query and the refusal's reason shown to the model; the second query
    /// is the one run. A twin on the last attempt is handed on as written,
    /// for `ask` to refuse; a query nobody wrote is never made.
    #[tokio::test]
    async fn the_retry_is_shown_why_the_query_was_refused() {
        let (out, seen) = written(&[TWIN, FIXED]).await;
        let (query, calls, not_run, _) = out.unwrap();
        assert_eq!(calls, 2);
        assert_eq!(not_run.len(), 1);
        assert_eq!(not_run[0]["query"], TWIN.trim());
        assert!(
            not_run[0]["why"]
                .as_str()
                .unwrap()
                .contains("query_invalid")
        );
        assert_eq!(query, serde_json::from_str::<Value>(FIXED).unwrap());
        assert_eq!(seen[0].user, prompt().user);
        let retry = &seen[1].user;
        assert!(retry.starts_with(&prompt().user), "{retry}");
        assert!(retry.contains("query_invalid"), "{retry}");
        assert!(
            retry.contains(
                "\"linked by coin.mint to the mint named 'London'\" and also \"not linked by coin.mint to the mint named 'London'\""
            ),
            "{retry}"
        );
        assert!(retry.contains(TWIN.trim()), "{retry}");

        let (out, seen) = written(&[TWIN, TWIN]).await;
        let (query, calls, not_run, dropped) = out.unwrap();
        assert!(dropped.is_empty(), "a twin is never dropped: {dropped:?}");
        assert_eq!((calls, seen.len(), not_run.len()), (2, 2, 1));
        assert_eq!(query, serde_json::from_str::<Value>(TWIN).unwrap());

        let (out, seen) = written(&["not json", FIXED]).await;
        assert_eq!(out.unwrap().1, 2);
        assert!(
            seen[1].user.contains("It was not run: it did not parse"),
            "{}",
            seen[1].user
        );

        let (out, seen) = written(&[FIXED]).await;
        assert_eq!((out.unwrap().1, seen.len()), (1, 1));
    }

    /// A negation the question does not ask for is refused and the retry is
    /// shown why; one that cites the question's own words is run.
    #[tokio::test]
    async fn a_negation_the_question_does_not_ask_for_is_retried() {
        let (out, seen) = written(&[STRAY, FIXED]).await;
        let (query, calls, not_run, _) = out.unwrap();
        assert_eq!((calls, not_run.len()), (2, 1));
        assert_eq!(query, serde_json::from_str::<Value>(FIXED).unwrap());
        let retry = &seen[1].user;
        assert!(
            retry.contains("excludes \"not linked by attribution.subject to any attribution\""),
            "{retry}"
        );
        assert!(retry.contains("names no words of the question"), "{retry}");

        let (out, seen) = written(&[CITED_WRONG, FIXED]).await;
        assert_eq!(out.unwrap().1, 2);
        assert!(
            seen[1].user.contains("the question does not say \"never\""),
            "{}",
            seen[1].user
        );

        let (out, seen) = written(&[ASKED]).await;
        assert_eq!((out.unwrap().1, seen.len()), (1, 1));

        // The retry still excludes what the question does not ask for: the
        // query runs without exactly that condition, the written one kept in
        // `not_run`, the dropped one named; the asked negation stays.
        let (out, _) = written(&[STRAY, STRAY_AND_ASKED]).await;
        let (query, calls, not_run, dropped) = out.unwrap();
        assert_eq!(calls, 2);
        assert_eq!(
            dropped,
            vec!["not linked by attribution.subject to any attribution".to_string()]
        );
        assert_eq!(not_run.len(), 2);
        assert_eq!(not_run[1]["query"], STRAY_AND_ASKED.trim());
        let kept: TypedQuery = serde_json::from_value(query).unwrap();
        assert_eq!(kept.relations.len(), 1);
        assert_eq!(kept.relations[0].relation, "coin.mint");
        assert_eq!(kept.filters.len(), 1, "the asked negation stays");

        // The fallback names what the answer leaves out, in its notes and
        // its `asked_as`.
        let mut answer = json!({ "asked_as": "every coin: linked by coin.mint to the mint named 'London'", "notes": [] });
        mark_dropped(&mut answer, &json!(dropped));
        assert_eq!(
            answer["asked_as"],
            "every coin: linked by coin.mint to the mint named 'London'; dropped: not linked by attribution.subject to any attribution, which the question does not ask for"
        );
        assert!(
            answer["notes"][0]
                .as_str()
                .unwrap()
                .contains("dropped: not linked")
        );
    }

    const QUESTION: &str = "Which coins were struck at London, other than the gold ones?";
    const STRAY_AND_ASKED: &str = r#"{"target_type":"coin","filters":[
        {"attribute":"metal","op":"eq","value":"gold","negate":true,"asked_by":"other than"}],
        "relations":[{"relation":"coin.mint","other_type":"mint","other_name":"London","negate":false},
        {"relation":"attribution.subject","other_type":"attribution","negate":true,"asked_by":"not"}]}"#;
    const STRAY: &str = r#"{"target_type":"coin","relations":[
        {"relation":"coin.mint","other_type":"mint","other_name":"London","negate":false},
        {"relation":"attribution.subject","other_type":"attribution","negate":true}]}"#;
    const CITED_WRONG: &str = r#"{"target_type":"coin","relations":[
        {"relation":"coin.mint","other_type":"mint","other_name":"London","negate":false},
        {"relation":"attribution.subject","other_type":"attribution","negate":true,"asked_by":"never"}]}"#;
    const ASKED: &str = r#"{"target_type":"coin","filters":[
        {"attribute":"metal","op":"eq","value":"gold","negate":true,"asked_by":"Other than"}],
        "relations":[{"relation":"coin.mint","other_type":"mint","other_name":"London","negate":false}]}"#;
}
