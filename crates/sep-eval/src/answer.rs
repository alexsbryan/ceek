// SPDX-License-Identifier: AGPL-3.0-or-later
//! The answer pass (docs/SEP_EVAL_PLAN.md step 7).
//!
//! One prompt per question: the question, the retrieval lane's passages with
//! their titles and placed chunk ids, and the `[Atlas highlights]` block built
//! from the family's placed records on those passages. The 35B answers through
//! llama-server's OpenAI endpoint; the server's `--reasoning-format deepseek`
//! returns the thinking separately, so the answer and its reasoning are
//! recorded apart. An empty answer is recorded as empty — a real result.
//!
//! Every answer is stamped with the model file, the server flags, the prompt
//! template's hash and the rendered prompt's hash, the reasoning length, and
//! whether the forced-close message fired.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::bank::LoadedBank;

/// The fixed text the answer server injects before the end-of-thinking tag
/// when the budget runs out. The runner records it so the detection is not a
/// guess.
pub const DEFAULT_BUDGET_MESSAGE: &str =
    "The thinking budget is exhausted. Close the thinking and answer now.";

/// Under this many characters a quote is a fragment or a citation, not a
/// highlight a reader can use (the atlas reader's own floor).
const MIN_HIGHLIGHT_CHARS: usize = 60;

/// Where and how to run the answer pass.
#[derive(Debug, Clone)]
pub struct AnswerConfig {
    pub endpoint: String,
    pub model_file: String,
    pub model: String,
    pub prompt_template: PathBuf,
    pub atlas_index: PathBuf,
    pub family: String,
    pub retrieval: PathBuf,
    pub reasoning_budget: u32,
    pub reasoning_budget_message: String,
    pub reasoning_format: String,
    pub max_tokens: u32,
    pub temperature: f32,
    pub limit: usize,
    /// Include the family's `[Atlas highlights]` block. The chunks-only arm
    /// of the ontology ablation sets this false; every other pass sets true.
    pub highlights: bool,
    /// No retrieval and no highlights: the pre-training floor. The prompt is
    /// the closed-book template; the passages and the block are empty.
    pub closed_book: bool,
}

/// One answer, with its stamps.
#[derive(Debug, Clone, Serialize)]
pub struct AnswerRow {
    pub question_id: String,
    pub question: String,
    pub answer: String,
    pub reasoning_chars: usize,
    pub budget_hit: bool,
    pub finish_reason: Option<String>,
    pub prompt_template_sha: String,
    pub rendered_prompt_sha: String,
    pub retrieved: Vec<RetrievedRef>,
    pub highlights: Vec<String>,
    pub elapsed_ms: u128,
}

/// The retrieval evidence the answer was built from.
#[derive(Debug, Clone, Serialize)]
pub struct RetrievedRef {
    pub chunk_id: Option<u64>,
    pub title: Option<String>,
    pub score: f32,
}

/// The whole answer pass.
#[derive(Debug, Clone, Serialize)]
pub struct AnswerRun {
    pub bank: String,
    pub bank_sha: String,
    pub retrieval: String,
    pub endpoint: String,
    pub model_file: String,
    pub model: String,
    pub server_model: Option<String>,
    pub flags: AnswerFlags,
    pub prompt_template: String,
    pub prompt_template_sha: String,
    pub rows: Vec<AnswerRow>,
    pub budget_hits: usize,
    pub budget_hit_fraction: f32,
    pub started_at_unix: u64,
}

/// The server-side settings every answer inherited.
#[derive(Debug, Clone, Serialize)]
pub struct AnswerFlags {
    pub reasoning_budget: u32,
    pub reasoning_budget_message: String,
    pub reasoning_format: String,
    pub max_tokens: u32,
    pub temperature: f32,
    pub limit: usize,
    /// Include the family's `[Atlas highlights]` block. The chunks-only arm
    /// of the ontology ablation sets this false; every other pass sets true.
    pub highlights: bool,
    /// No retrieval and no highlights: the pre-training floor. The prompt is
    /// the closed-book template; the passages and the block are empty.
    pub closed_book: bool,
}

#[derive(Debug, Deserialize)]
struct RetrievalFile {
    rows: Vec<RetrievalRowFile>,
}

#[derive(Debug, Deserialize)]
struct RetrievalRowFile {
    question_id: String,
    retrieved: Vec<RetrievedFile>,
}

#[derive(Debug, Deserialize)]
struct RetrievedFile {
    chunk_id: Option<u64>,
    title: Option<String>,
    score: f32,
    content: String,
}

#[derive(Debug, Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<ChatMessage<'a>>,
    temperature: f32,
    max_tokens: u32,
}

#[derive(Debug, Serialize)]
struct ChatMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Debug, Deserialize)]
struct ChatResponse {
    model: Option<String>,
    choices: Vec<ChatChoice>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatMessageOut,
    finish_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ChatMessageOut {
    content: Option<String>,
    reasoning_content: Option<String>,
}

/// Run the answer pass.
pub async fn run(loaded: &LoadedBank, config: &AnswerConfig) -> Result<AnswerRun, String> {
    let template = std::fs::read_to_string(&config.prompt_template)
        .map_err(|e| format!("{}: {e}", config.prompt_template.display()))?;
    let template_sha = kernel_types::ContentHash::of_str(&template).to_hex();
    let retrieval_text = std::fs::read_to_string(&config.retrieval)
        .map_err(|e| format!("{}: {e}", config.retrieval.display()))?;
    let retrieval: RetrievalFile = serde_json::from_str(&retrieval_text)
        .map_err(|e| format!("{}: {e}", config.retrieval.display()))?;
    let by_id: BTreeMap<&str, &RetrievalRowFile> = retrieval
        .rows
        .iter()
        .map(|row| (row.question_id.as_str(), row))
        .collect();
    let highlights = if config.highlights && !config.closed_book {
        highlights(config, &retrieval.rows)?
    } else {
        BTreeMap::new()
    };

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(900))
        .build()
        .map_err(|e| format!("http client: {e}"))?;
    let url = format!("{}/chat/completions", config.endpoint.trim_end_matches('/'));
    let started_at_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let mut rows = Vec::with_capacity(loaded.bank.questions.len());
    let mut server_model = None;
    for question in &loaded.bank.questions {
        let retrieval_row = by_id
            .get(question.id.as_str())
            .ok_or_else(|| format!("no retrieval row for question `{}`", question.id))?;
        let passages = if config.closed_book {
            String::new()
        } else {
            render_passages(&retrieval_row.retrieved, config.limit)
        };
        let block = if config.highlights && !config.closed_book {
            render_highlights(&retrieval_row.retrieved, &highlights)
        } else {
            String::new()
        };
        let prompt = template
            .replace("{question}", &question.question)
            .replace("{passages}", &passages)
            .replace("{highlights}", &block);
        let rendered_sha = kernel_types::ContentHash::of_str(&prompt).to_hex();
        let request = ChatRequest {
            model: &config.model,
            messages: vec![
                ChatMessage {
                    role: "system",
                    content: "You answer from the passages provided and cite their chunk ids.",
                },
                ChatMessage {
                    role: "user",
                    content: &prompt,
                },
            ],
            temperature: config.temperature,
            max_tokens: config.max_tokens,
        };
        let started = std::time::Instant::now();
        let response = client
            .post(&url)
            .json(&request)
            .send()
            .await
            .map_err(|e| format!("question `{}`: {url}: {e}", question.id))?;
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|e| format!("question `{}`: read: {e}", question.id))?;
        if !status.is_success() {
            return Err(format!(
                "question `{}`: {url}: {status}: {body}",
                question.id
            ));
        }
        let parsed: ChatResponse = serde_json::from_str(&body)
            .map_err(|e| format!("question `{}`: reply is not JSON: {e}", question.id))?;
        if server_model.is_none() {
            server_model = parsed.model.clone();
        }
        let choice = parsed
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| format!("question `{}`: no choice in the reply", question.id))?;
        let answer = choice.message.content.unwrap_or_default();
        let reasoning = choice.message.reasoning_content.unwrap_or_default();
        let budget_hit = !config.reasoning_budget_message.is_empty()
            && reasoning.contains(&config.reasoning_budget_message);
        rows.push(AnswerRow {
            question_id: question.id.clone(),
            question: question.question.clone(),
            answer,
            reasoning_chars: reasoning.chars().count(),
            budget_hit,
            finish_reason: choice.finish_reason,
            prompt_template_sha: template_sha.clone(),
            rendered_prompt_sha: rendered_sha,
            retrieved: if config.closed_book {
                Vec::new()
            } else {
                retrieval_row
                    .retrieved
                    .iter()
                    .take(config.limit)
                    .map(|chunk| RetrievedRef {
                        chunk_id: chunk.chunk_id,
                        title: chunk.title.clone(),
                        score: chunk.score,
                    })
                    .collect()
            },
            highlights: if config.highlights && !config.closed_book {
                highlights_for(&retrieval_row.retrieved, &highlights)
            } else {
                Vec::new()
            },
            elapsed_ms: started.elapsed().as_millis(),
        });
    }
    let budget_hits = rows.iter().filter(|row| row.budget_hit).count();
    let budget_hit_fraction = if rows.is_empty() {
        0.0
    } else {
        budget_hits as f32 / rows.len() as f32
    };
    Ok(AnswerRun {
        bank: loaded.bank.bank.name.clone(),
        bank_sha: loaded.sha.clone(),
        retrieval: config.retrieval.display().to_string(),
        endpoint: config.endpoint.clone(),
        model_file: config.model_file.clone(),
        model: config.model.clone(),
        server_model,
        flags: AnswerFlags {
            reasoning_budget: config.reasoning_budget,
            reasoning_budget_message: config.reasoning_budget_message.clone(),
            reasoning_format: config.reasoning_format.clone(),
            max_tokens: config.max_tokens,
            temperature: config.temperature,
            limit: config.limit,
            highlights: config.highlights,
            closed_book: config.closed_book,
        },
        prompt_template: config.prompt_template.display().to_string(),
        prompt_template_sha: template_sha,
        rows,
        budget_hits,
        budget_hit_fraction,
        started_at_unix,
    })
}

/// The family's placed records on the retrieved chunks, by chunk id.
fn highlights(
    config: &AnswerConfig,
    rows: &[RetrievalRowFile],
) -> Result<BTreeMap<u64, Vec<String>>, String> {
    let wanted: BTreeSet<u64> = rows
        .iter()
        .flat_map(|row| row.retrieved.iter())
        .filter_map(|chunk| chunk.chunk_id)
        .collect();
    let layer = corpus_index::index::read_ontology_layer(&config.atlas_index, &config.family)
        .map_err(|e| format!("{}: {e}", config.atlas_index.display()))?
        .ok_or_else(|| {
            format!(
                "{} has no ontology/{} family",
                config.atlas_index.display(),
                config.family
            )
        })?;
    let mut out: BTreeMap<u64, Vec<String>> = BTreeMap::new();
    for row in &layer.rows {
        let Some(chunk_id) = row.chunk_id else {
            continue;
        };
        if !wanted.contains(&chunk_id) {
            continue;
        }
        if let Some(text) = highlight(row) {
            let entry = out.entry(chunk_id).or_default();
            if !entry.contains(&text) {
                entry.push(text);
            }
        }
    }
    for texts in out.values_mut() {
        texts.sort();
        texts.truncate(4);
    }
    Ok(out)
}

fn highlight(row: &corpus_index::index::OntologyRow) -> Option<String> {
    let slug = row
        .doc_id
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(row.doc_id.as_str());
    let payload: serde_json::Value = serde_json::from_str(&row.payload).ok()?;
    let data = payload.get("data")?;
    let atom_type = payload.get("atom_type").and_then(|v| v.as_str());
    let (label, quote) = match atom_type {
        Some("Entity") => {
            let name = data
                .get("canonical_name")
                .and_then(|v| v.as_str())
                .unwrap_or(row.kind.as_str());
            let quote = data
                .get("defining_quote")
                .and_then(|v| v.as_str())
                .or(row.quote.as_deref())?;
            (format!("Defining {name} ({slug})"), quote)
        }
        Some("Claim") => {
            let quote = data
                .get("quotable_excerpt")
                .and_then(|v| v.as_str())
                .or(row.quote.as_deref())?;
            (format!("[{} ({slug})]", row.kind), quote)
        }
        _ => (format!("[{} ({slug})]", row.kind), row.quote.as_deref()?),
    };
    let quote = quote.trim();
    if quote.chars().count() < MIN_HIGHLIGHT_CHARS {
        return None;
    }
    Some(format!("{label}: \"{quote}\""))
}

fn render_passages(retrieved: &[RetrievedFile], limit: usize) -> String {
    retrieved
        .iter()
        .take(limit)
        .enumerate()
        .map(|(i, chunk)| {
            let id = chunk
                .chunk_id
                .map_or_else(|| "unplaced".to_string(), |id| id.to_string());
            format!(
                "--- passage {}: {} (chunk {}) ---\n{}",
                i + 1,
                chunk.title.as_deref().unwrap_or("untitled"),
                id,
                chunk.content
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn render_highlights(
    retrieved: &[RetrievedFile],
    highlights: &BTreeMap<u64, Vec<String>>,
) -> String {
    let mut lines = vec!["[Atlas highlights]".to_string()];
    for chunk in retrieved {
        let Some(id) = chunk.chunk_id else {
            continue;
        };
        let Some(texts) = highlights.get(&id) else {
            continue;
        };
        for text in texts.iter().take(3) {
            lines.push(text.clone());
            if lines.len() >= 13 {
                return lines.join("\n");
            }
        }
    }
    if lines.len() == 1 {
        lines.push("(no placed atlas quote for these passages)".to_string());
    }
    lines.join("\n")
}

fn highlights_for(
    retrieved: &[RetrievedFile],
    highlights: &BTreeMap<u64, Vec<String>>,
) -> Vec<String> {
    let block = render_highlights(retrieved, highlights);
    block
        .lines()
        .skip(1)
        .map(str::to_string)
        .filter(|line| !line.starts_with('('))
        .collect()
}

/// The path's file name, for the model stamp.
pub fn file_name(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_string()
}
