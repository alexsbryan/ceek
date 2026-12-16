// SPDX-License-Identifier: AGPL-3.0-or-later
//! `sep-eval replay --bank <toml> --baseline <json> [--expect <mean>]`
//! scores a saved synth run's answers with the ported scorer, no model called.
//!
//! `sep-eval retrieval --bank <toml> --vectors <json> --indexes <dir>` runs
//! hybrid search top `--limit` for every question and scores the retrieved
//! chunks (docs/SEP_EVAL_PLAN.md step 6). It exits 1 when the chunk-fact mean
//! is farther than `--halt` from the baseline, so the answer pass does not
//! start on a changed retrieval.

use std::path::PathBuf;
use std::process::ExitCode;

use sep_eval::answer::{self, AnswerConfig};
use sep_eval::bank;
use sep_eval::judge::{self, JudgeConfig, Verdict};
use sep_eval::retrieval::{self, RetrievalConfig};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::from(2)
        }
    }
}

fn run(args: &[String]) -> Result<bool, String> {
    match args.first().map(String::as_str) {
        Some("replay") => replay(&args[1..]),
        Some("retrieval") => retrieval_cmd(&args[1..]),
        Some("answer") => answer_cmd(&args[1..]),
        Some("judge-calibration") => judge_calibration_cmd(&args[1..]),
        Some("judge") => judge_cmd(&args[1..]),
        _ => Err(usage()),
    }
}

fn replay(args: &[String]) -> Result<bool, String> {
    let mut bank_path: Option<PathBuf> = None;
    let mut baseline: Option<PathBuf> = None;
    let mut expect: Option<f32> = None;
    let mut i = 0;
    while i < args.len() {
        let value = args.get(i + 1).ok_or_else(replay_usage)?;
        match args[i].as_str() {
            "--bank" => bank_path = Some(value.into()),
            "--baseline" => baseline = Some(value.into()),
            "--expect" => {
                expect = Some(
                    value
                        .parse()
                        .map_err(|_| format!("--expect {value}: not a number"))?,
                )
            }
            other => return Err(format!("unknown argument `{other}`\n{}", replay_usage())),
        }
        i += 2;
    }
    let bank_path = bank_path.ok_or_else(replay_usage)?;
    let baseline = baseline.ok_or_else(replay_usage)?;

    let loaded = bank::load(&bank_path)?;
    let text =
        std::fs::read_to_string(&baseline).map_err(|e| format!("{}: {e}", baseline.display()))?;
    let saved: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", baseline.display()))?;
    let result = sep_eval::replay::replay_synth(&loaded.bank, &saved)?;

    println!(
        "bank {} ({} questions, sha {})",
        loaded.bank.bank.name,
        loaded.bank.questions.len(),
        &loaded.sha[..16]
    );
    let disagreeing: Vec<&str> = result
        .rows
        .iter()
        .filter(|r| !r.agrees_with_saved)
        .map(|r| r.question_id.as_str())
        .collect();
    println!(
        "rows agreeing with saved fact lists: {}/{}",
        result.rows.len() - disagreeing.len(),
        result.rows.len()
    );
    for id in &disagreeing {
        println!("  disagrees: {id}");
    }
    println!("mean of per-question ratios: {}", fmt(result.mean));
    println!("pooled matched/scorable:     {}", fmt(result.pooled));

    let mean_ok = match (expect, result.mean) {
        (Some(want), Some(got)) => {
            let ok = (got - want).abs() <= 0.0005;
            println!("expect {want}: {}", if ok { "ok" } else { "MISMATCH" });
            ok
        }
        (Some(_), None) => false,
        (None, _) => true,
    };
    Ok(disagreeing.is_empty() && mean_ok)
}

fn retrieval_cmd(args: &[String]) -> Result<bool, String> {
    let mut bank_path: Option<PathBuf> = None;
    let mut vectors: Option<PathBuf> = None;
    let mut indexes: Option<PathBuf> = None;
    let mut corpus: Option<String> = None;
    let mut limit = 30usize;
    let mut out: Option<PathBuf> = None;
    let mut baseline_fact = 0.956f32;
    let mut baseline_source = 0.882f32;
    let mut halt_by = 0.03f32;
    let mut i = 0;
    while i < args.len() {
        let value = args.get(i + 1).ok_or_else(retrieval_usage)?;
        match args[i].as_str() {
            "--bank" => bank_path = Some(value.into()),
            "--vectors" => vectors = Some(value.into()),
            "--indexes" => indexes = Some(value.into()),
            "--corpus" => corpus = Some(value.clone()),
            "--limit" => {
                limit = value
                    .parse()
                    .map_err(|_| format!("--limit {value}: not a number"))?
            }
            "--out" => out = Some(value.into()),
            "--baseline-fact" => {
                baseline_fact = value
                    .parse()
                    .map_err(|_| format!("--baseline-fact {value}: not a number"))?
            }
            "--baseline-source" => {
                baseline_source = value
                    .parse()
                    .map_err(|_| format!("--baseline-source {value}: not a number"))?
            }
            "--halt" => {
                halt_by = value
                    .parse()
                    .map_err(|_| format!("--halt {value}: not a number"))?
            }
            other => return Err(format!("unknown argument `{other}`\n{}", retrieval_usage())),
        }
        i += 2;
    }
    let bank_path = bank_path.ok_or_else(retrieval_usage)?;
    let vectors = vectors.ok_or_else(retrieval_usage)?;
    let indexes = indexes.ok_or_else(retrieval_usage)?;
    let loaded = bank::load(&bank_path)?;
    let stored = retrieval::load_vectors(&vectors)?;
    let corpus = corpus.unwrap_or_else(|| loaded.bank.bank.corpus.clone());
    let config = RetrievalConfig {
        indexes,
        corpus,
        limit,
        baseline_fact,
        baseline_source,
        halt_by,
    };
    let runtime = tokio::runtime::Runtime::new().map_err(|e| format!("tokio: {e}"))?;
    let run = runtime.block_on(retrieval::run(&loaded, &stored, &config))?;

    println!(
        "bank {} ({} questions, sha {})",
        run.bank,
        run.rows.len(),
        &run.bank_sha[..16]
    );
    println!(
        "index {} · corpus {} · limit {}",
        run.index, run.corpus, run.limit
    );
    println!("vectors {}", vectors.display());
    for row in &run.rows {
        println!(
            "  {:<48} fact {}  source {}",
            row.question_id,
            fmt(row.fact.ratio()),
            fmt(row.source.ratio())
        );
        for fact in &row.fact.missing {
            println!("    missing fact: {fact}");
        }
        for source in &row.source.missing {
            println!("    missing source: {source}");
        }
    }
    println!(
        "fact mean:   {} (baseline {:.4}, delta {})",
        fmt(run.fact_mean),
        run.baseline_fact,
        delta(run.fact_mean, run.baseline_fact)
    );
    println!(
        "source mean: {} (baseline {:.4}, delta {})",
        fmt(run.source_mean),
        run.baseline_source,
        delta(run.source_mean, run.baseline_source)
    );
    match &run.halt_reason {
        Some(reason) => println!("halt: yes — {reason}"),
        None => println!("halt: no (rule {:.4})", config.halt_by),
    }
    if let Some(path) = out {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(&run).map_err(|e| format!("run json: {e}"))?;
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("wrote {}", path.display());
    }
    Ok(!run.halt)
}

fn answer_cmd(args: &[String]) -> Result<bool, String> {
    let mut bank_path: Option<PathBuf> = None;
    let mut retrieval: Option<PathBuf> = None;
    let mut atlas: Option<PathBuf> = None;
    let mut family = "sep-atlas".to_string();
    let mut endpoint = "http://127.0.0.1:8080/v1".to_string();
    let mut model_file: Option<PathBuf> = None;
    let mut model: Option<String> = None;
    let mut prompt: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut reasoning_budget = 2048u32;
    let mut budget_message = answer::DEFAULT_BUDGET_MESSAGE.to_string();
    let mut reasoning_format = "deepseek".to_string();
    let mut max_tokens = 4096u32;
    let mut temperature = 0.0f32;
    let mut limit = 30usize;
    let mut highlights = true;
    let mut closed_book = false;
    let mut only: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--no-highlights" {
            highlights = false;
            i += 1;
            continue;
        }
        if args[i] == "--closed-book" {
            closed_book = true;
            highlights = false;
            i += 1;
            continue;
        }
        let value = args.get(i + 1).ok_or_else(answer_usage)?;
        match args[i].as_str() {
            "--bank" => bank_path = Some(value.into()),
            "--retrieval" => retrieval = Some(value.into()),
            "--atlas" => atlas = Some(value.into()),
            "--family" => family = value.clone(),
            "--endpoint" => endpoint = value.clone(),
            "--model-file" => model_file = Some(value.into()),
            "--model" => model = Some(value.clone()),
            "--prompt" => prompt = Some(value.into()),
            "--out" => out = Some(value.into()),
            "--reasoning-budget" => {
                reasoning_budget = value
                    .parse()
                    .map_err(|_| format!("--reasoning-budget {value}: not a number"))?
            }
            "--budget-message" => budget_message = value.clone(),
            "--reasoning-format" => reasoning_format = value.clone(),
            "--max-tokens" => {
                max_tokens = value
                    .parse()
                    .map_err(|_| format!("--max-tokens {value}: not a number"))?
            }
            "--temperature" => {
                temperature = value
                    .parse()
                    .map_err(|_| format!("--temperature {value}: not a number"))?
            }
            "--limit" => {
                limit = value
                    .parse()
                    .map_err(|_| format!("--limit {value}: not a number"))?
            }
            "--only" => only = Some(value.clone()),
            other => return Err(format!("unknown argument `{other}`\n{}", answer_usage())),
        }
        i += 2;
    }
    let bank_path = bank_path.ok_or_else(answer_usage)?;
    let retrieval = retrieval.ok_or_else(answer_usage)?;
    let atlas = atlas.ok_or_else(answer_usage)?;
    let model_file = model_file.ok_or_else(answer_usage)?;
    let prompt = prompt.ok_or_else(answer_usage)?;
    let out = out.ok_or_else(answer_usage)?;
    let model = model.unwrap_or_else(|| answer::file_name(&model_file));
    let mut loaded = bank::load(&bank_path)?;
    if let Some(only) = &only {
        loaded
            .bank
            .questions
            .retain(|question| &question.id == only);
        if loaded.bank.questions.is_empty() {
            return Err(format!("no question `{only}` in {}", bank_path.display()));
        }
    }
    let config = AnswerConfig {
        endpoint,
        model_file: model_file.display().to_string(),
        model,
        prompt_template: prompt,
        atlas_index: atlas,
        family,
        retrieval,
        reasoning_budget,
        reasoning_budget_message: budget_message,
        reasoning_format,
        max_tokens,
        temperature,
        limit,
        highlights,
        closed_book,
    };
    let runtime = tokio::runtime::Runtime::new().map_err(|e| format!("tokio: {e}"))?;
    let run = runtime.block_on(answer::run(&loaded, &config))?;
    println!(
        "bank {} ({} questions, sha {})",
        run.bank,
        run.rows.len(),
        &run.bank_sha[..16]
    );
    println!("retrieval {}", run.retrieval);
    println!(
        "model {} (server {}) via {} · budget {} · max_tokens {} · limit {} · highlights {} · closed-book {}",
        run.model_file,
        run.server_model.as_deref().unwrap_or("?"),
        run.endpoint,
        run.flags.reasoning_budget,
        run.flags.max_tokens,
        run.flags.limit,
        if run.flags.highlights { "on" } else { "off" },
        if run.flags.closed_book { "yes" } else { "no" }
    );
    for row in &run.rows {
        println!(
            "  {:<48} answer {:>5}c · reasoning {:>6}c · budget {} · finish {} · {}ms",
            row.question_id,
            row.answer.chars().count(),
            row.reasoning_chars,
            if row.budget_hit { "hit" } else { "no" },
            row.finish_reason.as_deref().unwrap_or("?"),
            row.elapsed_ms
        );
    }
    println!(
        "budget hits: {}/{} ({:.1}%)",
        run.budget_hits,
        run.rows.len(),
        run.budget_hit_fraction * 100.0
    );
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(&run).map_err(|e| format!("answers json: {e}"))?;
    std::fs::write(&out, text).map_err(|e| format!("{}: {e}", out.display()))?;
    println!("wrote {}", out.display());
    if run.budget_hit_fraction > 0.25 {
        println!(
            "BUDGET: more than 25% of answers hit the budget; raise it once and rerun              (record the new row)"
        );
        return Ok(false);
    }
    Ok(true)
}

fn judge_cmd(args: &[String]) -> Result<bool, String> {
    let mut bank_path: Option<PathBuf> = None;
    let mut answers: Option<PathBuf> = None;
    let mut retrieval: Option<PathBuf> = None;
    let mut endpoint = "http://127.0.0.1:8081/v1".to_string();
    let mut answer_endpoint = "http://127.0.0.1:8080/v1".to_string();
    let mut model_file: Option<PathBuf> = None;
    let mut model: Option<String> = None;
    let mut out: Option<PathBuf> = None;
    let mut reasoning_budget = 2048u32;
    let mut budget_message = answer::DEFAULT_BUDGET_MESSAGE.to_string();
    let mut reasoning_format = "deepseek".to_string();
    let mut max_tokens = 2560u32;
    let mut temperature = 0.0f32;
    let mut only: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let value = args.get(i + 1).ok_or_else(judge_usage)?;
        match args[i].as_str() {
            "--bank" => bank_path = Some(value.into()),
            "--answers" => answers = Some(value.into()),
            "--retrieval" => retrieval = Some(value.into()),
            "--endpoint" => endpoint = value.clone(),
            "--answer-endpoint" => answer_endpoint = value.clone(),
            "--model-file" => model_file = Some(value.into()),
            "--model" => model = Some(value.clone()),
            "--out" => out = Some(value.into()),
            "--reasoning-budget" => {
                reasoning_budget = value
                    .parse()
                    .map_err(|_| format!("--reasoning-budget {value}: not a number"))?
            }
            "--budget-message" => budget_message = value.clone(),
            "--reasoning-format" => reasoning_format = value.clone(),
            "--max-tokens" => {
                max_tokens = value
                    .parse()
                    .map_err(|_| format!("--max-tokens {value}: not a number"))?
            }
            "--temperature" => {
                temperature = value
                    .parse()
                    .map_err(|_| format!("--temperature {value}: not a number"))?
            }
            "--only" => only = Some(value.clone()),
            other => return Err(format!("unknown argument `{other}`\n{}", judge_usage())),
        }
        i += 2;
    }
    let bank_path = bank_path.ok_or_else(judge_usage)?;
    let answers = answers.ok_or_else(judge_usage)?;
    let retrieval = retrieval.ok_or_else(judge_usage)?;
    let model_file = model_file.ok_or_else(judge_usage)?;
    let out = out.ok_or_else(judge_usage)?;
    let model = model.unwrap_or_else(|| answer::file_name(&model_file));
    judge::check_pinned_model(&model_file)?;
    judge::check_answer_server_down(&answer_endpoint)?;
    let mut loaded = bank::load(&bank_path)?;
    if let Some(only) = &only {
        loaded
            .bank
            .questions
            .retain(|question| &question.id == only);
        if loaded.bank.questions.is_empty() {
            return Err(format!("no question `{only}` in {}", bank_path.display()));
        }
    }
    let config = judge::JudgeRunConfig {
        answers,
        retrieval,
        judge: JudgeConfig {
            endpoint,
            model_file: model_file.display().to_string(),
            model,
            reasoning_budget,
            reasoning_budget_message: budget_message,
            reasoning_format,
            max_tokens,
            temperature,
        },
    };
    let runtime = tokio::runtime::Runtime::new().map_err(|e| format!("tokio: {e}"))?;
    let client = judge::client()?;
    let record = runtime.block_on(judge::run_record(&loaded, &config, &client))?;
    println!(
        "bank {} ({} questions, sha {})",
        record.bank,
        record.rows.len(),
        &record.bank_sha[..16]
    );
    println!("answers {}", record.answers);
    println!("retrieval {}", record.retrieval);
    println!(
        "judge {} via {} · budget {} · max_tokens {}",
        record.judge_model_file,
        record.judge_model,
        record.judge_flags.reasoning_budget,
        record.judge_flags.max_tokens
    );
    for row in &record.rows {
        println!(
            "  {:<48} strict {} · chunk {} · source {} · judge yes {} no {} cnj {}",
            row.question_id,
            fmt(row.strict_answer.ratio()),
            fmt(row.chunk_fact.ratio()),
            fmt(row.source.ratio()),
            row.judged_yes,
            row.judged_no,
            row.could_not_judge
        );
        for fact in &row.facts {
            if fact.verdict == Verdict::CouldNotJudge {
                println!("    could-not-judge: {}", fact.fact);
            }
        }
    }
    println!(
        "facts {} · judged yes {} · judged no {} · could-not-judge {} · never ran {}",
        record.facts, record.judged_yes, record.judged_no, record.could_not_judge, record.never_ran
    );
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(&record).map_err(|e| format!("judge json: {e}"))?;
    std::fs::write(&out, text).map_err(|e| format!("{}: {e}", out.display()))?;
    println!("wrote {}", out.display());
    Ok(true)
}

#[derive(serde::Deserialize)]
struct SavedFile {
    results: Vec<SavedResult>,
}

#[derive(serde::Deserialize)]
struct SavedResult {
    question_id: String,
    synth: SavedSynth,
}

#[derive(serde::Deserialize)]
struct SavedSynth {
    answer: String,
    #[serde(default)]
    judge_evidence: Vec<SavedVerdict>,
}

#[derive(serde::Deserialize)]
struct SavedVerdict {
    fact: String,
    present: bool,
}

#[derive(serde::Serialize)]
struct CalibrationRun {
    bank: String,
    bank_sha: String,
    saved: String,
    endpoint: String,
    model_file: String,
    model: String,
    server_model: Option<String>,
    flags: CalibrationFlags,
    prompt_sha: String,
    rows: Vec<CalibrationRow>,
    facts: usize,
    agree: usize,
    disagree: usize,
    could_not_judge: usize,
    could_not_judge_fraction: f32,
    started_at_unix: u64,
}

#[derive(serde::Serialize)]
struct CalibrationFlags {
    reasoning_budget: u32,
    reasoning_budget_message: String,
    reasoning_format: String,
    max_tokens: u32,
    temperature: f32,
}

#[derive(serde::Serialize)]
struct CalibrationRow {
    question_id: String,
    answer_chars: usize,
    facts: Vec<CalibrationFact>,
    agree: usize,
    disagree: usize,
    could_not_judge: usize,
}

#[derive(serde::Serialize)]
struct CalibrationFact {
    fact: String,
    old_present: Option<bool>,
    new_verdict: Verdict,
    evidence: Option<String>,
    agree: Option<bool>,
    elapsed_ms: u128,
}

fn judge_calibration_cmd(args: &[String]) -> Result<bool, String> {
    let mut bank_path: Option<PathBuf> = None;
    let mut saved: Option<PathBuf> = None;
    let mut endpoint = "http://127.0.0.1:8081/v1".to_string();
    let mut answer_endpoint = "http://127.0.0.1:8080/v1".to_string();
    let mut model_file: Option<PathBuf> = None;
    let mut model: Option<String> = None;
    let mut out: Option<PathBuf> = None;
    let mut reasoning_budget = 2048u32;
    let mut budget_message = answer::DEFAULT_BUDGET_MESSAGE.to_string();
    let mut reasoning_format = "deepseek".to_string();
    let mut max_tokens = 2560u32;
    let mut temperature = 0.0f32;
    let mut only: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let value = args.get(i + 1).ok_or_else(judge_calibration_usage)?;
        match args[i].as_str() {
            "--bank" => bank_path = Some(value.into()),
            "--saved" => saved = Some(value.into()),
            "--endpoint" => endpoint = value.clone(),
            "--answer-endpoint" => answer_endpoint = value.clone(),
            "--model-file" => model_file = Some(value.into()),
            "--model" => model = Some(value.clone()),
            "--out" => out = Some(value.into()),
            "--reasoning-budget" => {
                reasoning_budget = value
                    .parse()
                    .map_err(|_| format!("--reasoning-budget {value}: not a number"))?
            }
            "--budget-message" => budget_message = value.clone(),
            "--reasoning-format" => reasoning_format = value.clone(),
            "--max-tokens" => {
                max_tokens = value
                    .parse()
                    .map_err(|_| format!("--max-tokens {value}: not a number"))?
            }
            "--temperature" => {
                temperature = value
                    .parse()
                    .map_err(|_| format!("--temperature {value}: not a number"))?
            }
            "--only" => only = Some(value.clone()),
            other => {
                return Err(format!(
                    "unknown argument `{other}`\n{}",
                    judge_calibration_usage()
                ))
            }
        }
        i += 2;
    }
    let bank_path = bank_path.ok_or_else(judge_calibration_usage)?;
    let saved_path = saved.ok_or_else(judge_calibration_usage)?;
    let model_file = model_file.ok_or_else(judge_calibration_usage)?;
    let out = out.ok_or_else(judge_calibration_usage)?;
    let model = model.unwrap_or_else(|| answer::file_name(&model_file));
    judge::check_pinned_model(&model_file)?;
    judge::check_answer_server_down(&answer_endpoint)?;
    let mut loaded = bank::load(&bank_path)?;
    if let Some(only) = &only {
        loaded
            .bank
            .questions
            .retain(|question| &question.id == only);
        if loaded.bank.questions.is_empty() {
            return Err(format!("no question `{only}` in {}", bank_path.display()));
        }
    }
    let saved_text = std::fs::read_to_string(&saved_path)
        .map_err(|e| format!("{}: {e}", saved_path.display()))?;
    let saved_file: SavedFile =
        serde_json::from_str(&saved_text).map_err(|e| format!("{}: {e}", saved_path.display()))?;
    let by_id: std::collections::BTreeMap<&str, &SavedResult> = saved_file
        .results
        .iter()
        .map(|row| (row.question_id.as_str(), row))
        .collect();
    let config = JudgeConfig {
        endpoint,
        model_file: model_file.display().to_string(),
        model,
        reasoning_budget,
        reasoning_budget_message: budget_message,
        reasoning_format,
        max_tokens,
        temperature,
    };
    let runtime = tokio::runtime::Runtime::new().map_err(|e| format!("tokio: {e}"))?;
    let started_at_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let prompt_sha = kernel_types::ContentHash::of_str(judge::FACT_JUDGE_PROMPT).to_hex();
    let client = judge::client()?;
    let mut rows = Vec::with_capacity(loaded.bank.questions.len());
    let mut server_model = None;
    let mut facts = 0usize;
    let mut agree = 0usize;
    let mut disagree = 0usize;
    let mut could_not_judge = 0usize;
    for question in &loaded.bank.questions {
        let saved_row = by_id
            .get(question.id.as_str())
            .ok_or_else(|| format!("no saved row for question `{}`", question.id))?;
        let old: std::collections::BTreeMap<&str, bool> = saved_row
            .synth
            .judge_evidence
            .iter()
            .map(|v| (v.fact.as_str(), v.present))
            .collect();
        let verdicts = runtime.block_on(judge::judge_facts(
            &client,
            &config,
            &question.expected_facts,
            &saved_row.synth.answer,
        ));
        if server_model.is_none() {
            server_model = Some(String::new());
        }
        let mut row_agree = 0usize;
        let mut row_disagree = 0usize;
        let mut row_cnj = 0usize;
        let mut details = Vec::with_capacity(verdicts.len());
        for verdict in verdicts {
            facts += 1;
            let old_present = old.get(verdict.fact.as_str()).copied();
            let agreement = match (verdict.verdict, old_present) {
                (Verdict::Yes, Some(true)) | (Verdict::No, Some(false)) => Some(true),
                (Verdict::Yes, Some(false)) | (Verdict::No, Some(true)) => Some(false),
                _ => None,
            };
            match agreement {
                Some(true) => {
                    agree += 1;
                    row_agree += 1;
                }
                Some(false) => {
                    disagree += 1;
                    row_disagree += 1;
                }
                None => {
                    if verdict.verdict == Verdict::CouldNotJudge {
                        could_not_judge += 1;
                        row_cnj += 1;
                    }
                }
            }
            details.push(CalibrationFact {
                fact: verdict.fact,
                old_present,
                new_verdict: verdict.verdict,
                evidence: verdict.evidence,
                agree: agreement,
                elapsed_ms: verdict.elapsed_ms,
            });
        }
        rows.push(CalibrationRow {
            question_id: question.id.clone(),
            answer_chars: saved_row.synth.answer.chars().count(),
            facts: details,
            agree: row_agree,
            disagree: row_disagree,
            could_not_judge: row_cnj,
        });
    }
    let fraction = if facts == 0 {
        0.0
    } else {
        could_not_judge as f32 / facts as f32
    };
    let run = CalibrationRun {
        bank: loaded.bank.bank.name.clone(),
        bank_sha: loaded.sha.clone(),
        saved: saved_path.display().to_string(),
        endpoint: config.endpoint.clone(),
        model_file: config.model_file.clone(),
        model: config.model.clone(),
        server_model,
        flags: CalibrationFlags {
            reasoning_budget: config.reasoning_budget,
            reasoning_budget_message: config.reasoning_budget_message.clone(),
            reasoning_format: config.reasoning_format.clone(),
            max_tokens: config.max_tokens,
            temperature: config.temperature,
        },
        prompt_sha,
        rows,
        facts,
        agree,
        disagree,
        could_not_judge,
        could_not_judge_fraction: fraction,
        started_at_unix,
    };
    println!(
        "bank {} ({} questions, sha {})",
        run.bank,
        run.rows.len(),
        &run.bank_sha[..16]
    );
    println!("saved {}", run.saved);
    println!(
        "judge {} via {} · budget {} · max_tokens {}",
        run.model_file, run.endpoint, run.flags.reasoning_budget, run.flags.max_tokens
    );
    for row in &run.rows {
        println!(
            "  {:<48} agree {} · disagree {} · could-not-judge {}",
            row.question_id, row.agree, row.disagree, row.could_not_judge
        );
        for fact in &row.facts {
            if fact.agree == Some(false) {
                println!(
                    "    disagree: {} (old {}, new {:?})",
                    fact.fact,
                    fact.old_present.unwrap_or(false),
                    fact.new_verdict
                );
            }
            if fact.new_verdict == Verdict::CouldNotJudge {
                println!("    could-not-judge: {}", fact.fact);
            }
        }
    }
    println!(
        "facts {} · agree {} · disagree {} · could-not-judge {} ({:.1}%)",
        run.facts,
        run.agree,
        run.disagree,
        run.could_not_judge,
        run.could_not_judge_fraction * 100.0
    );
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(&run).map_err(|e| format!("calibration json: {e}"))?;
    std::fs::write(&out, text).map_err(|e| format!("{}: {e}", out.display()))?;
    println!("wrote {}", out.display());
    if run.could_not_judge_fraction > 0.05 {
        println!("COULD-NOT-JUDGE above 5%; fix the judge call before step 9");
        return Ok(false);
    }
    Ok(true)
}

fn delta(value: Option<f32>, baseline: f32) -> String {
    value.map_or_else(|| "none".to_string(), |v| format!("{:+0.4}", v - baseline))
}

fn fmt(v: Option<f32>) -> String {
    v.map_or_else(
        || "none (nothing scorable)".to_string(),
        |x| format!("{x:.4}"),
    )
}

fn usage() -> String {
    format!(
        "usage:\n  sep-eval replay --bank <toml> --baseline <json> [--expect <mean>]\n  \
         sep-eval retrieval --bank <toml> --vectors <json> --indexes <dir> [--corpus <id>] \
         [--limit 30] [--out <json>] [--baseline-fact 0.956] [--baseline-source 0.882] \
         [--halt 0.03]\n  \
         sep-eval answer --bank <toml> --retrieval <json> --atlas <index-dir> \
         --model-file <path> --prompt <md> --out <json>"
    )
}

fn answer_usage() -> String {
    "usage: sep-eval answer --bank <toml> --retrieval <json> --atlas <index-dir> \
     [--family sep-atlas] [--endpoint http://127.0.0.1:8080/v1] --model-file <path> \
     [--model <name>] --prompt <md> --out <json> [--reasoning-budget 2048] \
     [--budget-message <text>] [--reasoning-format deepseek] [--max-tokens 4096] \
     [--temperature 0] [--limit 30] [--only <question-id>] [--no-highlights] [--closed-book]"
        .to_string()
}

fn judge_usage() -> String {
    "usage: sep-eval judge --bank <toml> --answers <json> --retrieval <json> \
     [--endpoint http://127.0.0.1:8081/v1] --model-file <path> [--model <name>] \
     --out <json> [--reasoning-budget 2048] [--budget-message <text>] \
     [--reasoning-format deepseek] [--max-tokens 2560] [--temperature 0] [--only <id>] [--answer-endpoint <url>]"
        .to_string()
}

fn judge_calibration_usage() -> String {
    "usage: sep-eval judge-calibration --bank <toml> --saved <json> \
     [--endpoint http://127.0.0.1:8081/v1] --model-file <path> [--model <name>] \
     --out <json> [--reasoning-budget 2048] [--budget-message <text>] \
     [--reasoning-format deepseek] [--max-tokens 2560] [--temperature 0] [--only <id>] [--answer-endpoint <url>]"
        .to_string()
}

fn replay_usage() -> String {
    "usage: sep-eval replay --bank <toml> --baseline <json> [--expect <mean>]".to_string()
}

fn retrieval_usage() -> String {
    "usage: sep-eval retrieval --bank <toml> --vectors <json> --indexes <dir> \
     [--corpus <id>] [--limit 30] [--out <json>] [--baseline-fact 0.956] \
     [--baseline-source 0.882] [--halt 0.03]"
        .to_string()
}
