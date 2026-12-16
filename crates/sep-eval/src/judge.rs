// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai bench/crates/sovereign-cli-bench/src/eval_cmd/score.rs@9dda35829 (the fact-judge prompt, its system message and the JSON contract)
//! The fact judge (docs/SEP_EVAL_PLAN.md steps 8 and 9).
//!
//! One call per expected fact: the answer and the fact go to the local 27B,
//! which answers JSON `{"present":"yes"|"no","evidence":"..."}`. The prompt is
//! the commonwealth-ai fact-judge prompt verbatim, so the calibration compares
//! the 27B with the old judge on the same question. A reply with no parseable
//! JSON is `could-not-judge`, never `no`; it is counted and listed, not
//! retried.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// The fact-judge system message, verbatim.
pub const FACT_JUDGE_SYSTEM: &str = "You evaluate whether answers convey concepts. Be generous: \
     mention-in-context counts. Respond with JSON only.";

/// The fact-judge prompt, verbatim. `{fact}` and `{answer}` are the two
/// substitutions.
pub const FACT_JUDGE_PROMPT: &str =
    "You are evaluating an answer against a list of relevant concepts, \
     one at a time. The answer responds to a broader question, so a \
     concept counts as present if it appears anywhere in the answer in a \
     way that bears on the topic — direct mention, paraphrase, contextual \
     inference, or as one item in a larger list. Mark \"yes\" if a \
     reasonable instructor would credit a student for surfacing the concept. \
     Mark \"no\" only if the concept is genuinely absent from the answer, \
     or mentioned only in an unrelated way.\n\n\
     Quote a short verbatim span from the answer as evidence (≤30 words), \
     or write \"(absent)\" if the concept is not there.\n\n\
     Concept: {fact}\n\n\
     Answer:\n{answer}\n\n\
     Respond with JSON only.";

/// One fact's verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Yes,
    No,
    CouldNotJudge,
}

/// One judged fact, with the judge's evidence and its raw reply.
#[derive(Debug, Clone, Serialize)]
pub struct FactVerdict {
    pub fact: String,
    pub verdict: Verdict,
    pub evidence: Option<String>,
    pub raw: Option<String>,
    pub elapsed_ms: u128,
    /// A transport or HTTP error, the only case the runner retries.
    pub retryable: bool,
    /// Calls made, 1 when the first reply was usable.
    pub attempts: usize,
}

/// Where and how to call the judge.
#[derive(Debug, Clone)]
pub struct JudgeConfig {
    pub endpoint: String,
    pub model_file: String,
    pub model: String,
    pub reasoning_budget: u32,
    pub reasoning_budget_message: String,
    pub reasoning_format: String,
    pub max_tokens: u32,
    pub temperature: f32,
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
    choices: Vec<ChatChoice>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatMessageOut,
}

#[derive(Debug, Deserialize)]
struct ChatMessageOut {
    content: Option<String>,
}

/// The client the judge calls share.
pub fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|e| format!("http client: {e}"))
}

/// Judge every fact against one answer.
pub async fn judge_facts(
    client: &reqwest::Client,
    config: &JudgeConfig,
    facts: &[String],
    answer: &str,
) -> Vec<FactVerdict> {
    let mut out = Vec::with_capacity(facts.len());
    for fact in facts {
        let mut verdict = judge_fact(client, config, fact, answer).await;
        while verdict.retryable && verdict.attempts < 3 {
            verdict = judge_fact(client, config, fact, answer).await;
            verdict.attempts += 1;
        }
        verdict.retryable = false;
        out.push(verdict);
    }
    out
}

/// Judge one fact. A transport error is `could-not-judge` with the error as
/// its raw text; the caller counts it rather than retrying.
pub async fn judge_fact(
    client: &reqwest::Client,
    config: &JudgeConfig,
    fact: &str,
    answer: &str,
) -> FactVerdict {
    let prompt = FACT_JUDGE_PROMPT
        .replace("{fact}", fact)
        .replace("{answer}", answer);
    let request = ChatRequest {
        model: &config.model,
        messages: vec![
            ChatMessage {
                role: "system",
                content: FACT_JUDGE_SYSTEM,
            },
            ChatMessage {
                role: "user",
                content: &prompt,
            },
        ],
        temperature: config.temperature,
        max_tokens: config.max_tokens,
    };
    let url = format!("{}/chat/completions", config.endpoint.trim_end_matches('/'));
    let started = std::time::Instant::now();
    let response = match client.post(&url).json(&request).send().await {
        Ok(response) => response,
        Err(e) => {
            return FactVerdict {
                fact: fact.to_string(),
                verdict: Verdict::CouldNotJudge,
                evidence: None,
                raw: Some(format!("{url}: {e}")),
                elapsed_ms: started.elapsed().as_millis(),
                retryable: true,
                attempts: 1,
            }
        }
    };
    let status = response.status();
    let body = match response.text().await {
        Ok(body) => body,
        Err(e) => {
            return FactVerdict {
                fact: fact.to_string(),
                verdict: Verdict::CouldNotJudge,
                evidence: None,
                raw: Some(format!("{url}: read: {e}")),
                elapsed_ms: started.elapsed().as_millis(),
                retryable: true,
                attempts: 1,
            }
        }
    };
    if !status.is_success() {
        return FactVerdict {
            fact: fact.to_string(),
            verdict: Verdict::CouldNotJudge,
            evidence: None,
            raw: Some(format!("{url}: {status}: {body}")),
            elapsed_ms: started.elapsed().as_millis(),
            retryable: true,
            attempts: 1,
        };
    }
    let parsed: ChatResponse = match serde_json::from_str(&body) {
        Ok(parsed) => parsed,
        Err(e) => {
            return FactVerdict {
                fact: fact.to_string(),
                verdict: Verdict::CouldNotJudge,
                evidence: None,
                raw: Some(format!("reply is not JSON: {e}: {body}")),
                elapsed_ms: started.elapsed().as_millis(),
                retryable: false,
                attempts: 1,
            }
        }
    };
    let content = parsed
        .choices
        .into_iter()
        .next()
        .and_then(|choice| choice.message.content)
        .unwrap_or_default();
    let (verdict, evidence) = parse_judgement(&content);
    FactVerdict {
        fact: fact.to_string(),
        verdict,
        evidence,
        raw: Some(content),
        elapsed_ms: started.elapsed().as_millis(),
        retryable: false,
        attempts: 1,
    }
}

/// Parse `{"present":"yes"|"no","evidence":"..."}`. Anything else is
/// `could-not-judge`, never `no`.
pub fn parse_judgement(content: &str) -> (Verdict, Option<String>) {
    let Some(json) = json_object(content) else {
        return (Verdict::CouldNotJudge, None);
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&json) else {
        return (Verdict::CouldNotJudge, None);
    };
    let verdict = match value.get("present") {
        Some(serde_json::Value::String(s)) if s.eq_ignore_ascii_case("yes") => Verdict::Yes,
        Some(serde_json::Value::String(s)) if s.eq_ignore_ascii_case("no") => Verdict::No,
        Some(serde_json::Value::String(s)) if s.eq_ignore_ascii_case("true") => Verdict::Yes,
        Some(serde_json::Value::String(s)) if s.eq_ignore_ascii_case("false") => Verdict::No,
        Some(serde_json::Value::Bool(true)) => Verdict::Yes,
        Some(serde_json::Value::Bool(false)) => Verdict::No,
        _ => return (Verdict::CouldNotJudge, None),
    };
    let evidence = value
        .get("evidence")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    (verdict, evidence)
}

/// The first balanced `{...}` object in the reply, tolerating a code fence.
fn json_object(content: &str) -> Option<String> {
    let start = content.find('{')?;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, c) in content[start..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(content[start..start + offset + c.len_utf8()].to_string());
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_json_reply_parses() {
        assert_eq!(
            parse_judgement("{\"present\":\"yes\",\"evidence\":\"the quote\"}"),
            (Verdict::Yes, Some("the quote".to_string()))
        );
        assert_eq!(
            parse_judgement("{\"present\":\"no\",\"evidence\":\"(absent)\"}").0,
            Verdict::No
        );
    }

    #[test]
    fn a_fenced_reply_parses() {
        let (verdict, evidence) = parse_judgement(
            "```json\n{\"present\":\"yes\",\"evidence\":\"a {brace} inside\"}\n```",
        );
        assert_eq!(verdict, Verdict::Yes);
        assert_eq!(evidence.as_deref(), Some("a {brace} inside"));
    }

    #[test]
    fn a_boolean_present_is_a_verdict() {
        assert_eq!(
            parse_judgement("{\"concept\":\"x\",\"present\":true,\"evidence\":\"q\"}").0,
            Verdict::Yes,
            "the 27B writes `present` as a boolean"
        );
        assert_eq!(
            parse_judgement("{\"present\":false,\"evidence\":\"(absent)\"}").0,
            Verdict::No
        );
    }

    #[test]
    fn a_reply_without_json_is_could_not_judge() {
        assert_eq!(
            parse_judgement("Yes, the concept is present.").0,
            Verdict::CouldNotJudge,
            "plant: a reply that does not parse is could-not-judge, not no"
        );
        assert_eq!(
            parse_judgement("{\"present\":\"maybe\"}").0,
            Verdict::CouldNotJudge
        );
    }
}

/// Where the full judge pass reads its inputs.
#[derive(Debug, Clone)]
pub struct JudgeRunConfig {
    pub answers: std::path::PathBuf,
    pub retrieval: std::path::PathBuf,
    pub judge: JudgeConfig,
}

/// The full-run judge record (step 9): one row per question, every fact with
/// its verdict and evidence, and the strict, chunk and source scores beside
/// it.
#[derive(Debug, Clone, Serialize)]
pub struct JudgeRecord {
    pub bank: String,
    pub bank_sha: String,
    pub answers: String,
    pub retrieval: String,
    pub answer_model_file: String,
    pub answer_flags: serde_json::Value,
    pub answer_prompt_sha: String,
    pub judge_model_file: String,
    pub judge_model: String,
    pub judge_flags: JudgeFlags,
    pub judge_prompt_sha: String,
    pub rows: Vec<JudgeQuestion>,
    pub facts: usize,
    pub judged_yes: usize,
    pub judged_no: usize,
    pub could_not_judge: usize,
    pub never_ran: usize,
    pub started_at_unix: u64,
}

/// The judge server's settings, stamped on the record.
#[derive(Debug, Clone, Serialize)]
pub struct JudgeFlags {
    pub reasoning_budget: u32,
    pub reasoning_budget_message: String,
    pub reasoning_format: String,
    pub max_tokens: u32,
    pub temperature: f32,
}

/// One question's judged record.
#[derive(Debug, Clone, Serialize)]
pub struct JudgeQuestion {
    pub question_id: String,
    pub question: String,
    pub answer: String,
    pub retrieved: serde_json::Value,
    pub highlights: Vec<String>,
    pub strict_answer: crate::score::FactScore,
    pub chunk_fact: crate::score::FactScore,
    pub source: crate::score::SourceScore,
    /// Section fallbacks the evidence fetcher made for this question. The
    /// highlights are the family's placed records, so this lane makes none.
    pub fallbacks: usize,
    pub facts: Vec<FactVerdict>,
    pub judged_yes: usize,
    pub judged_no: usize,
    pub could_not_judge: usize,
}

/// Judge every fact in an answers file and combine it with the retrieval
/// scores. The answer server must already be stopped; this pass calls only
/// the judge endpoint.
pub async fn run_record(
    loaded: &crate::bank::LoadedBank,
    config: &JudgeRunConfig,
    client: &reqwest::Client,
) -> Result<JudgeRecord, String> {
    let answers: serde_json::Value = read_json(&config.answers)?;
    let retrieval: serde_json::Value = read_json(&config.retrieval)?;
    let answer_rows = answers
        .get("rows")
        .and_then(|v| v.as_array())
        .ok_or_else(|| format!("{}: no rows", config.answers.display()))?;
    let retrieval_rows = retrieval
        .get("rows")
        .and_then(|v| v.as_array())
        .ok_or_else(|| format!("{}: no rows", config.retrieval.display()))?;
    let answers_by_id = rows_by_id(answer_rows);
    let retrieval_by_id = rows_by_id(retrieval_rows);
    let started_at_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut rows = Vec::with_capacity(loaded.bank.questions.len());
    let mut facts = 0usize;
    let mut judged_yes = 0usize;
    let mut judged_no = 0usize;
    let mut could_not_judge = 0usize;
    for question in &loaded.bank.questions {
        let answer_row = answers_by_id
            .get(&question.id)
            .ok_or_else(|| format!("no answer for question `{}`", question.id))?;
        let retrieval_row = retrieval_by_id
            .get(&question.id)
            .ok_or_else(|| format!("no retrieval row for question `{}`", question.id))?;
        let answer = answer_row
            .get("answer")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let highlights: Vec<String> = answer_row
            .get("highlights")
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let retrieved = answer_row
            .get("retrieved")
            .cloned()
            .unwrap_or_else(|| serde_json::Value::Array(Vec::new()));
        let strict_answer = crate::score::score_facts_in_text(&question.expected_facts, &answer);
        let chunk_fact: crate::score::FactScore = serde_json::from_value(
            retrieval_row
                .get("fact")
                .cloned()
                .ok_or_else(|| format!("question `{}`: no chunk fact score", question.id))?,
        )
        .map_err(|e| format!("question `{}`: chunk fact: {e}", question.id))?;
        let source: crate::score::SourceScore = serde_json::from_value(
            retrieval_row
                .get("source")
                .cloned()
                .ok_or_else(|| format!("question `{}`: no source score", question.id))?,
        )
        .map_err(|e| format!("question `{}`: source: {e}", question.id))?;
        let verdicts = judge_facts(client, &config.judge, &question.expected_facts, &answer).await;
        let mut row_yes = 0usize;
        let mut row_no = 0usize;
        let mut row_cnj = 0usize;
        for verdict in &verdicts {
            facts += 1;
            match verdict.verdict {
                Verdict::Yes => {
                    judged_yes += 1;
                    row_yes += 1;
                }
                Verdict::No => {
                    judged_no += 1;
                    row_no += 1;
                }
                Verdict::CouldNotJudge => {
                    could_not_judge += 1;
                    row_cnj += 1;
                }
            }
        }
        rows.push(JudgeQuestion {
            question_id: question.id.clone(),
            question: question.question.clone(),
            answer,
            retrieved,
            highlights,
            strict_answer,
            chunk_fact,
            source,
            fallbacks: 0,
            facts: verdicts,
            judged_yes: row_yes,
            judged_no: row_no,
            could_not_judge: row_cnj,
        });
    }
    let judge_prompt_sha = kernel_types::ContentHash::of_str(FACT_JUDGE_PROMPT).to_hex();
    Ok(JudgeRecord {
        bank: loaded.bank.bank.name.clone(),
        bank_sha: loaded.sha.clone(),
        answers: config.answers.display().to_string(),
        retrieval: config.retrieval.display().to_string(),
        answer_model_file: answers
            .get("model_file")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        answer_flags: answers
            .get("flags")
            .cloned()
            .unwrap_or(serde_json::Value::Null),
        answer_prompt_sha: answers
            .get("prompt_template_sha")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        judge_model_file: config.judge.model_file.clone(),
        judge_model: config.judge.model.clone(),
        judge_flags: JudgeFlags {
            reasoning_budget: config.judge.reasoning_budget,
            reasoning_budget_message: config.judge.reasoning_budget_message.clone(),
            reasoning_format: config.judge.reasoning_format.clone(),
            max_tokens: config.judge.max_tokens,
            temperature: config.judge.temperature,
        },
        judge_prompt_sha,
        rows,
        facts,
        judged_yes,
        judged_no,
        could_not_judge,
        never_ran: 0,
        started_at_unix,
    })
}

fn rows_by_id(
    rows: &[serde_json::Value],
) -> std::collections::BTreeMap<String, &serde_json::Value> {
    rows.iter()
        .filter_map(|row| {
            row.get("question_id")
                .and_then(|v| v.as_str())
                .map(|id| (id.to_string(), row))
        })
        .collect()
}

fn read_json(path: &std::path::Path) -> Result<serde_json::Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The pinned judge: file name and byte size (docs/SEP_EVAL_PLAN.md §3).
pub const PINNED_JUDGE_MODEL: &str = "Qwen3.8-27B-UD-Q6_K_XL.gguf";
/// 25.92 GB, the file the plan pins.
pub const PINNED_JUDGE_BYTES: u64 = 25_924_152_384;

/// Refuse a judge model that is not the pinned file. Plant 6: an unpinned or
/// unknown model refuses to run.
pub fn check_pinned_model(path: &std::path::Path) -> Result<(), String> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if name != PINNED_JUDGE_MODEL {
        return Err(format!(
            "judge model `{name}` is not the pinned {PINNED_JUDGE_MODEL}; refusing to run"
        ));
    }
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.len() != PINNED_JUDGE_BYTES {
        return Err(format!(
            "judge model {} is {} bytes, not the pinned {PINNED_JUDGE_BYTES}; refusing to run",
            path.display(),
            meta.len()
        ));
    }
    Ok(())
}

/// Refuse to judge while the answer server is still up. Plant 7: the judge
/// pass runs only after the answer server has stopped.
pub fn check_answer_server_down(endpoint: &str) -> Result<(), String> {
    use std::net::ToSocketAddrs;

    let Some(rest) = endpoint.split("://").nth(1) else {
        return Ok(());
    };
    let hostport = rest.split('/').next().unwrap_or(rest);
    let Ok(addrs) = hostport.to_socket_addrs() else {
        return Ok(());
    };
    for addr in addrs {
        if std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok() {
            return Err(format!(
                "the answer server is still up at {endpoint}; stop it before the judge pass"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod guard_tests {
    use super::*;

    #[test]
    fn an_unknown_model_name_refuses() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("some-other-27B.gguf");
        std::fs::write(&path, b"not the pinned model").unwrap();
        assert!(check_pinned_model(&path).is_err(), "plant 6");
    }

    #[test]
    fn the_pinned_name_with_the_wrong_size_refuses() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(PINNED_JUDGE_MODEL);
        std::fs::write(&path, b"short").unwrap();
        assert!(check_pinned_model(&path).is_err(), "plant 6: size");
    }

    #[test]
    fn a_live_answer_server_refuses() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        assert!(
            check_answer_server_down(&format!("http://{addr}/v1")).is_err(),
            "plant 7: the judge pass must refuse while the answer server is up"
        );
    }

    #[test]
    fn a_stopped_answer_server_passes() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        assert!(check_answer_server_down(&format!("http://{addr}/v1")).is_ok());
    }
}
