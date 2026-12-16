// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

fn manifest() -> Value {
    json!({"chapters": [
        {"id": "sec_1", "metadata": {"window_documents": "3"}},
        {"id": "sec_2", "metadata": {"window_documents": "4"}},
        {"id": "sec_3", "metadata": {"window_documents": "2"}},
        {"id": "sec_4", "metadata": {"window_documents": "5"}},
    ]})
}

fn success(chapter: &str, documents: Value) -> Phase1CheckpointEntry {
    serde_json::from_value(json!({
        "kind": "success",
        "chapter_id": chapter,
        "extracted": {
            "chapter_id": chapter,
            "questions": [],
            "section_extraction": {
                "section_id": chapter,
                "enrichment_depth": "extracted",
                "claims": [],
                "document_read": {"contract_fingerprint": "c", "documents": documents},
            },
        },
    }))
    .unwrap()
}

fn failure(chapter: &str, reason: &str) -> Phase1CheckpointEntry {
    serde_json::from_value(json!({
        "kind": "failure",
        "chapter_id": chapter,
        "failure": {"chapter_id": chapter, "reason": reason, "failure_kind": "chat_error"},
    }))
    .unwrap()
}

fn tokens(calls: u64, cost: Option<f64>) -> TokenSpendRecord {
    TokenSpendRecord {
        schema_version: 1,
        corpus_id: "c".into(),
        calls,
        prompt_tokens: 3000,
        completion_tokens: 1500,
        total_tokens: 4500,
        started_at_ms: 0,
        updated_at_ms: 0,
        calls_with_cost: if cost.is_some() { calls } else { 0 },
        cost_usd: cost,
    }
}

fn sample<'a>(asked: &'a [String]) -> Sample<'a> {
    Sample {
        corpus: "c",
        asker: Asker::Daemon,
        asked,
        in_flight: 8,
        wall_s: 30.0,
        extract_exit: Some(1),
    }
}

#[test]
fn an_unjudged_document_a_refusal_and_a_failed_chapter_are_each_reported() {
    let asked: Vec<String> = ["sec_1", "sec_2", "sec_3"].map(String::from).to_vec();
    let entries = [
        success(
            "sec_1",
            json!([
                {"document_id": "a", "status": "read",
                 "refused": [
                    {"kind": "fix", "reason": "its required field `change` is not read (no line names one): a fix without it is not one"},
                    {"kind": "fix", "reason": "its required field `change` is not read: a fix without it is not one"},
                    {"kind": "report", "reason": "the quote \"Issue 7 was\" is not in its document"},
                 ]},
                {"document_id": "b", "status": "could_not_judge", "reason": "every claim was refused"},
                {"document_id": "c", "status": "nothing_applicable"},
            ]),
        ),
        failure("sec_2", "chat error: inference deadline exceeded"),
    ];
    let (r, clean) = report(
        &sample(&asked),
        &entries,
        &manifest(),
        Some(&tokens(3, Some(0.03))),
    );
    assert!(!clean, "{r:#}");
    assert_eq!(r["clean"], false);
    assert_eq!(r["format"], FORMAT);
    // sec_1's document b, sec_2's four documents and sec_3's two, never reached.
    assert_eq!(r["documents"]["unjudged"], 7, "{r:#}");
    assert_eq!(r["documents"]["judged"], 2);
    assert_eq!(r["documents"]["unjudged_by_status"]["could_not_judge"], 1);
    assert_eq!(r["documents"]["unjudged_by_status"]["chapter_failed"], 4);
    assert_eq!(
        r["documents"]["unjudged_by_status"]["chapter_not_reached"],
        2
    );
    assert_eq!(r["chapters"]["failed"][0]["chapter"], "sec_2");
    assert_eq!(
        r["documents"]["unjudged_list"][0]["reason"],
        "every claim was refused"
    );

    assert_eq!(r["refused"]["total"], 3);
    let rules: Vec<&str> = r["refused"]["by_reason"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["reason"].as_str().unwrap())
        .collect();
    assert!(
        rules.contains(&"the quote \"_\" is not in its document"),
        "{rules:?}"
    );
    assert_eq!(r["missing_required"]["total"], 2);
    assert_eq!(r["missing_required"]["by_field"][0]["kind"], "fix");
    assert_eq!(r["missing_required"]["by_field"][0]["field"], "change");
    assert_eq!(r["missing_required"]["by_field"][0]["count"], 2);

    assert_eq!(r["calls"]["calls"], 3);
    assert_eq!(r["calls"]["per_call"]["prompt_tokens"], 1000.0);
    assert!((r["calls"]["per_call"]["cost_usd"].as_f64().unwrap() - 0.01).abs() < 1e-12);
    // Four chapters in the manifest at the rate of three asked.
    assert_eq!(r["projection"]["chapters"], 4);
    assert_eq!(r["projection"]["calls"], 4.0);
    assert!((r["projection"]["cost_usd"].as_f64().unwrap() - 0.04).abs() < 1e-12);
    assert_eq!(r["projection"]["wall_s"], 40.0);
}

#[test]
fn a_sample_whose_every_document_is_judged_is_clean_and_names_no_cost_it_was_not_told() {
    let asked: Vec<String> = vec!["sec_3".into()];
    let entries = [success(
        "sec_3",
        json!([
            {"document_id": "a", "status": "read"},
            {"document_id": "b", "status": "nothing_applicable"},
        ]),
    )];
    let (r, clean) = report(
        &sample(&asked),
        &entries,
        &manifest(),
        Some(&tokens(1, None)),
    );
    assert!(clean, "{r:#}");
    assert_eq!(r["documents"]["unjudged"], 0);
    assert_eq!(r["refused"]["total"], 0);
    assert_eq!(r["calls"]["cost_usd"], Value::Null);
    assert_eq!(r["projection"]["cost_usd"], Value::Null);
}

#[test]
fn a_reason_rule_blanks_its_quoted_values() {
    assert_eq!(
        reason_rule("its required field `change` is not read (x): a fix without it"),
        "its required field `_` is not read (x): a fix without it"
    );
    assert_eq!(reason_rule("quote \"abc\" and `d"), "quote \"_\" and `_`");
}

#[test]
fn the_arguments_name_a_corpus_and_its_sample() {
    let a = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
    let p = parse(&a("c --chapters s1,s2 --asker replay --keep")).unwrap();
    assert_eq!(p.chapters, ["s1", "s2"]);
    assert_eq!(p.asker, Asker::Replay);
    assert!(p.keep);
    assert!(parse(&a("c")).is_err());
    assert!(parse(&a("c --chapters ,")).is_err());
    assert!(parse(&a("--chapters s1")).is_err());
    assert!(parse(&a("c --chapters s1 --bogus")).is_err());
}
