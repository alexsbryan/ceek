//! Pure question planning and the draft-to-claim boundary.
use ceek_research::{
    Budget, Cardinality, DraftClaim, EvidenceRow, JudgeDecision, Ontology, ProposedSubquestion,
    QuestionProposal, Verdict, audit_drafts, plan_question,
};
use corpus_protocol::{Citation, CorpusRef, Fact, Query, Row, SemanticSupport};
use std::collections::BTreeMap;

fn ontology(fields: &[(&str, Cardinality)]) -> Ontology {
    Ontology {
        fields: fields
            .iter()
            .map(|(name, cardinality)| ((*name).to_string(), *cardinality))
            .collect(),
    }
}

fn citation(document: &str) -> Citation {
    Citation {
        at: CorpusRef {
            version: 1,
            corpus: "synthetic".into(),
            revision: "r1".into(),
        },
        document: document.into(),
        record_hash: format!("record-{document}"),
        start: 0,
        end: 4,
        quote_hash: format!("quote-{document}"),
    }
}

fn row(document: &str, subject: &str, field: &str, value: &str) -> Row {
    Row {
        fact: Fact {
            subject: subject.into(),
            field: field.into(),
            value: value.into(),
        },
        cite: citation(document),
    }
}

fn evidence(
    document: &str,
    origin: &str,
    text_hash: &str,
    subject: &str,
    field: &str,
    value: &str,
) -> EvidenceRow {
    EvidenceRow {
        row: row(document, subject, field, value),
        origin: origin.into(),
        text_hash: text_hash.into(),
    }
}

fn budget(searches: usize, fetches: usize, rounds: usize) -> Budget {
    Budget {
        searches,
        fetches,
        rounds,
    }
}

fn subquestion(id: &str, text: &str, targets: Vec<Query>) -> ProposedSubquestion {
    ProposedSubquestion {
        id: id.into(),
        text: text.into(),
        targets,
    }
}

fn draft(
    id: &str,
    subquestion: &str,
    subject: &str,
    field: &str,
    value: &str,
    witnesses: Vec<Citation>,
) -> DraftClaim {
    DraftClaim {
        id: id.into(),
        subquestion: subquestion.into(),
        fact: Fact {
            subject: subject.into(),
            field: field.into(),
            value: value.into(),
        },
        witnesses,
    }
}

fn decision(draft: &str, witness: &str, support: SemanticSupport) -> JudgeDecision {
    JudgeDecision {
        draft: draft.into(),
        witness: citation(witness),
        support,
    }
}

#[test]
fn unseen_question_plans_typed_targets_and_intents() {
    let fields = ontology(&[("record.cost", Cardinality::One)]);
    let question = "Which unreported obligation does the new ledger describe?";
    let proposal = QuestionProposal {
        subquestions: vec![subquestion(
            "sq1",
            "What obligation does the ledger report?",
            vec![Query::field("record.cost")],
        )],
        drafts: Vec::new(),
    };
    let remaining = budget(3, 3, 2);
    let plan = plan_question(question, &proposal, &fields, &[], &[], &remaining).unwrap();
    assert_eq!(plan.question, question);
    assert_eq!(plan.subquestions.len(), 1);
    assert_eq!(plan.subquestions[0].id, "sq1");
    assert!(!plan.subquestions[0].resolved);
    assert!(
        plan.subquestions[0]
            .gap
            .as_deref()
            .unwrap()
            .contains("record.cost")
    );
    assert!(plan.rejected_targets.is_empty());
    assert_eq!(plan.intents.len(), 1);
    assert_eq!(plan.intents[0].subquestion, "sq1");
    assert_eq!(plan.intents[0].query, Query::field("record.cost"));
    assert_eq!(plan.intents[0].limit, 3);
    assert!(plan.intents[0].gap.contains("unsearched target"));
    assert_eq!(plan.gaps, vec![plan.subquestions[0].gap.clone().unwrap()]);
    assert_eq!(
        plan_question(question, &proposal, &fields, &[], &[], &remaining).unwrap(),
        plan
    );

    // The proposal is a typed model value and rejects unknown fields.
    let encoded = serde_json::to_value(&proposal).unwrap();
    let decoded: QuestionProposal = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded, proposal);
    let mut forged = serde_json::to_value(&proposal).unwrap();
    forged["unexpected"] = serde_json::json!(true);
    assert!(serde_json::from_value::<QuestionProposal>(forged).is_err());

    let error = plan_question("   ", &proposal, &fields, &[], &[], &remaining).unwrap_err();
    assert!(matches!(error, corpus_protocol::Refusal::Invalid(_)));
}

#[test]
fn rejected_targets_are_named_and_not_planned() {
    let fields = ontology(&[("record.cost", Cardinality::One)]);
    let proposal = QuestionProposal {
        subquestions: vec![subquestion(
            "sq1",
            "Which cost and ghost value?",
            vec![
                Query::field("record.cost"),
                Query::field("record.ghost"),
                Query {
                    field: "record.cost".into(),
                    subject: None,
                    value: Some("   ".into()),
                },
            ],
        )],
        drafts: Vec::new(),
    };
    let plan = plan_question(
        "Which cost and ghost value?",
        &proposal,
        &fields,
        &[],
        &[],
        &budget(5, 5, 2),
    )
    .unwrap();
    assert_eq!(plan.rejected_targets.len(), 2);
    assert_eq!(plan.rejected_targets[0].query, Query::field("record.ghost"));
    assert!(
        plan.rejected_targets[0]
            .reason
            .contains("unknown ontology field")
    );
    assert!(plan.rejected_targets[1].reason.contains("empty value"));
    assert_eq!(
        plan.subquestions[0].targets,
        vec![Query::field("record.cost")]
    );
    assert!(!plan.subquestions[0].resolved);
    let gap = plan.subquestions[0].gap.as_deref().unwrap();
    assert!(gap.contains("record.ghost"));
    assert!(gap.contains("rejected"));
    assert_eq!(plan.intents.len(), 1);
    assert_eq!(plan.intents[0].query, Query::field("record.cost"));
}

#[test]
fn irrelevant_sources_and_unsupported_facts_are_rejected() {
    let fields = ontology(&[
        ("record.cost", Cardinality::One),
        ("record.owner", Cardinality::Many),
    ]);
    let evidence = vec![
        evidence(
            "a",
            "https://example.test/a",
            "text-a",
            "tram",
            "record.cost",
            "£10",
        ),
        evidence(
            "b",
            "https://example.test/b",
            "text-b",
            "tram",
            "record.owner",
            "Ada",
        ),
    ];
    let proposal = QuestionProposal {
        subquestions: vec![subquestion(
            "sq1",
            "Who owns the tram and what did it cost?",
            vec![Query::field("record.cost"), Query::field("record.owner")],
        )],
        drafts: vec![
            draft(
                "good",
                "sq1",
                "tram",
                "record.cost",
                "£10",
                vec![citation("a")],
            ),
            draft(
                "invented",
                "sq1",
                "tram",
                "record.cost",
                "£999",
                vec![citation("a")],
            ),
            draft(
                "wrong-source",
                "sq1",
                "tram",
                "record.cost",
                "£10",
                vec![citation("b")],
            ),
            draft(
                "off-ontology",
                "sq1",
                "tram",
                "record.ghost",
                "x",
                vec![citation("a")],
            ),
        ],
    };
    let decisions = vec![
        decision("good", "a", SemanticSupport::Supported),
        decision("invented", "a", SemanticSupport::Supported),
        decision("wrong-source", "b", SemanticSupport::Supported),
        decision("off-ontology", "a", SemanticSupport::Supported),
    ];
    let audit = audit_drafts(&proposal, &fields, &evidence, &decisions).unwrap();
    assert_eq!(audit.claims.len(), 1);
    assert_eq!(audit.claims[0].draft, "good");
    assert_eq!(audit.claims[0].claim.verdict, Verdict::CouldNotJudge);
    assert_eq!(
        audit.claims[0].claim.reason,
        "insufficient independent support"
    );
    let rejected: BTreeMap<&str, &str> = audit
        .rejected
        .iter()
        .map(|entry| (entry.id.as_str(), entry.reason.as_str()))
        .collect();
    assert_eq!(rejected.len(), 3);
    assert!(rejected["invented"].contains("unsupported fact"));
    assert!(rejected["wrong-source"].contains("not available evidence"));
    assert!(rejected["off-ontology"].contains("unsupported field"));
}

#[test]
fn partial_evidence_keeps_unresolved_subquestions_and_limits_intents() {
    let fields = ontology(&[
        ("record.cost", Cardinality::One),
        ("record.owner", Cardinality::Many),
    ]);
    let evidence = vec![evidence(
        "a",
        "https://example.test/a",
        "text-a",
        "tram",
        "record.cost",
        "£10",
    )];
    let proposal = QuestionProposal {
        subquestions: vec![
            subquestion(
                "sq1",
                "What did it cost?",
                vec![Query::field("record.cost")],
            ),
            subquestion("sq2", "Who owned it?", vec![Query::field("record.owner")]),
        ],
        drafts: vec![draft(
            "cost",
            "sq1",
            "tram",
            "record.cost",
            "£10",
            vec![citation("a")],
        )],
    };
    let plan = plan_question(
        "What did it cost and who owned it?",
        &proposal,
        &fields,
        &evidence,
        &[],
        &budget(2, 2, 1),
    )
    .unwrap();
    assert!(plan.subquestions[0].resolved);
    assert!(plan.subquestions[0].gap.is_none());
    assert!(!plan.subquestions[1].resolved);
    assert!(
        plan.subquestions[1]
            .gap
            .as_deref()
            .unwrap()
            .contains("record.owner")
    );
    assert_eq!(plan.intents.len(), 1);
    assert_eq!(plan.intents[0].subquestion, "sq2");
    assert_eq!(plan.intents[0].query, Query::field("record.owner"));
    assert_eq!(plan.intents[0].limit, 2);
    assert_eq!(plan.gaps.len(), 1);
    assert!(plan.gaps[0].contains("sq2"));

    let decisions = vec![decision("cost", "a", SemanticSupport::Supported)];
    let audit = audit_drafts(&proposal, &fields, &evidence, &decisions).unwrap();
    assert_eq!(audit.claims.len(), 1);
    assert_eq!(audit.claims[0].claim.verdict, Verdict::CouldNotJudge);
    assert!(audit.unresolved.iter().any(|gap| gap.contains("sq2")));
    assert!(
        audit
            .unresolved
            .iter()
            .any(|gap| gap.contains("sq1") && gap.contains("no passed claim"))
    );

    let bounded = plan_question(
        "What did it cost and who owned it?",
        &proposal,
        &fields,
        &[],
        &[],
        &budget(1, 2, 1),
    )
    .unwrap();
    assert_eq!(bounded.intents.len(), 1);
    assert_eq!(bounded.intents[0].query, Query::field("record.cost"));
    assert_eq!(bounded.intents[0].limit, 1);
    assert!(
        bounded
            .gaps
            .iter()
            .any(|gap| gap.contains("sq2") && gap.contains("search budget exhausted"))
    );
}

#[test]
fn conflicting_witnesses_never_pass() {
    let fields = ontology(&[
        ("record.cost", Cardinality::One),
        ("record.tag", Cardinality::Many),
    ]);
    let evidence = vec![
        evidence(
            "a",
            "https://example.test/a",
            "text-a",
            "tram",
            "record.cost",
            "£10",
        ),
        evidence(
            "b",
            "https://example.test/b",
            "text-b",
            "tram",
            "record.cost",
            "£20",
        ),
        evidence(
            "c1",
            "https://example.test/c1",
            "text-c1",
            "tram",
            "record.tag",
            "red",
        ),
        evidence(
            "c2",
            "https://example.test/c2",
            "text-c2",
            "tram",
            "record.tag",
            "red",
        ),
        evidence(
            "d",
            "https://example.test/d",
            "text-d",
            "tram",
            "record.tag",
            "blue",
        ),
    ];
    let proposal = QuestionProposal {
        subquestions: vec![subquestion(
            "sq1",
            "What did it cost and what tags?",
            vec![Query::field("record.cost"), Query::field("record.tag")],
        )],
        drafts: vec![
            draft(
                "cost-a",
                "sq1",
                "tram",
                "record.cost",
                "£10",
                vec![citation("a")],
            ),
            draft(
                "cost-bad",
                "sq1",
                "tram",
                "record.cost",
                "£10",
                vec![citation("a")],
            ),
            draft(
                "tag-red",
                "sq1",
                "tram",
                "record.tag",
                "red",
                vec![citation("c1"), citation("c2")],
            ),
        ],
    };
    let decisions = vec![
        decision("cost-a", "a", SemanticSupport::Supported),
        decision("cost-bad", "a", SemanticSupport::Contradicted),
        decision("tag-red", "c1", SemanticSupport::Supported),
        decision("tag-red", "c2", SemanticSupport::Supported),
    ];
    let audit = audit_drafts(&proposal, &fields, &evidence, &decisions).unwrap();
    let claims: BTreeMap<&str, _> = audit
        .claims
        .iter()
        .map(|entry| (entry.draft.as_str(), &entry.claim))
        .collect();
    assert_eq!(claims["cost-a"].verdict, Verdict::CouldNotJudge);
    assert!(claims["cost-a"].reason.contains("conflicting values"));
    assert!(claims["cost-a"].reason.contains("£10"));
    assert!(claims["cost-a"].reason.contains("£20"));
    assert_eq!(claims["cost-bad"].verdict, Verdict::Failed);
    assert_eq!(claims["cost-bad"].reason, "contradictory evidence");
    assert_eq!(claims["tag-red"].verdict, Verdict::Passed);
}

#[test]
fn missing_judge_cannot_pass_and_unassessed_is_never_ran() {
    let fields = ontology(&[("record.cost", Cardinality::One)]);
    let evidence = vec![
        evidence(
            "a",
            "https://example.test/a",
            "text-a",
            "tram",
            "record.cost",
            "£10",
        ),
        evidence(
            "b",
            "https://example.test/b",
            "text-b",
            "tram",
            "record.cost",
            "£10",
        ),
        evidence(
            "same-origin",
            "https://example.test/a",
            "text-other",
            "tram",
            "record.cost",
            "£10",
        ),
    ];
    let proposal = QuestionProposal {
        subquestions: vec![subquestion(
            "sq1",
            "What did it cost?",
            vec![Query::field("record.cost")],
        )],
        drafts: vec![draft(
            "cost",
            "sq1",
            "tram",
            "record.cost",
            "£10",
            vec![citation("a"), citation("b")],
        )],
    };
    let audit = audit_drafts(&proposal, &fields, &evidence, &[]).unwrap();
    assert_eq!(audit.claims[0].claim.verdict, Verdict::NeverRan);
    assert_eq!(audit.claims[0].claim.reason, "missing judge decision");

    let partial = vec![decision("cost", "a", SemanticSupport::Supported)];
    let audit = audit_drafts(&proposal, &fields, &evidence, &partial).unwrap();
    assert_eq!(audit.claims[0].claim.verdict, Verdict::NeverRan);
    assert_eq!(audit.claims[0].claim.reason, "missing judge decision");

    let unassessed = vec![
        decision("cost", "a", SemanticSupport::Unassessed),
        decision("cost", "b", SemanticSupport::Unassessed),
    ];
    let audit = audit_drafts(&proposal, &fields, &evidence, &unassessed).unwrap();
    assert_eq!(audit.claims[0].claim.verdict, Verdict::NeverRan);
    assert_eq!(audit.claims[0].claim.reason, "no assessment");

    let unknown = vec![
        decision("cost", "a", SemanticSupport::Supported),
        decision("cost", "b", SemanticSupport::Unknown),
    ];
    let audit = audit_drafts(&proposal, &fields, &evidence, &unknown).unwrap();
    assert_eq!(audit.claims[0].claim.verdict, Verdict::CouldNotJudge);
    assert_eq!(
        audit.claims[0].claim.reason,
        "insufficient independent support"
    );

    let supported = vec![
        decision("cost", "a", SemanticSupport::Supported),
        decision("cost", "b", SemanticSupport::Supported),
    ];
    let audit = audit_drafts(&proposal, &fields, &evidence, &supported).unwrap();
    assert_eq!(audit.claims[0].claim.verdict, Verdict::Passed);
    assert_eq!(
        audit.claims[0].claim.reason,
        "two distinct origins and texts support this typed fact"
    );
    assert_eq!(audit.claims[0].claim.witnesses.len(), 2);

    // A shared origin never corroborates even with two different texts.
    let duplicate = QuestionProposal {
        subquestions: proposal.subquestions.clone(),
        drafts: vec![draft(
            "cost",
            "sq1",
            "tram",
            "record.cost",
            "£10",
            vec![citation("a"), citation("same-origin")],
        )],
    };
    let decisions = vec![
        decision("cost", "a", SemanticSupport::Supported),
        decision("cost", "same-origin", SemanticSupport::Supported),
    ];
    let audit = audit_drafts(&duplicate, &fields, &evidence, &decisions).unwrap();
    assert_eq!(audit.claims[0].claim.verdict, Verdict::CouldNotJudge);
    assert_eq!(
        audit.claims[0].claim.reason,
        "insufficient independent support"
    );

    // Decisions must name a proposed draft and one of its witnesses.
    let unknown_draft = vec![decision("absent", "a", SemanticSupport::Supported)];
    assert!(audit_drafts(&proposal, &fields, &evidence, &unknown_draft).is_err());
    let unknown_witness = vec![decision("cost", "c", SemanticSupport::Supported)];
    assert!(audit_drafts(&proposal, &fields, &evidence, &unknown_witness).is_err());
    let conflicting = vec![
        decision("cost", "a", SemanticSupport::Supported),
        decision("cost", "a", SemanticSupport::Contradicted),
    ];
    assert!(audit_drafts(&proposal, &fields, &evidence, &conflicting).is_err());
}

#[test]
fn continuation_is_deterministic_and_respects_committed_and_budget() {
    let fields = ontology(&[
        ("record.cost", Cardinality::One),
        ("record.owner", Cardinality::Many),
    ]);
    let proposal = QuestionProposal {
        subquestions: vec![
            subquestion(
                "sq1",
                "What did it cost?",
                vec![Query::field("record.cost")],
            ),
            subquestion("sq2", "Who owned it?", vec![Query::field("record.owner")]),
        ],
        drafts: Vec::new(),
    };
    let question = "What did it cost and who owned it?";
    let first = plan_question(question, &proposal, &fields, &[], &[], &budget(2, 2, 2)).unwrap();
    let queries: Vec<Query> = first
        .intents
        .iter()
        .map(|intent| intent.query.clone())
        .collect();
    assert_eq!(
        queries,
        vec![Query::field("record.cost"), Query::field("record.owner")]
    );
    assert_eq!(first.intents[0].limit, 2);
    assert_eq!(first.intents[1].limit, 1);
    assert_eq!(
        plan_question(question, &proposal, &fields, &[], &[], &budget(2, 2, 2)).unwrap(),
        first
    );

    let committed = vec![Query::field("record.cost")];
    let second = plan_question(
        question,
        &proposal,
        &fields,
        &[],
        &committed,
        &budget(2, 2, 2),
    )
    .unwrap();
    assert_eq!(second.intents.len(), 1);
    assert_eq!(second.intents[0].query, Query::field("record.owner"));
    assert_eq!(second.intents[0].limit, 2);
    assert!(second.gaps.iter().any(|gap| gap.contains("record.cost")));
    assert!(second.gaps.iter().any(|gap| gap.contains("searched")));

    let evidence = vec![evidence(
        "a",
        "https://example.test/a",
        "text-a",
        "tram",
        "record.cost",
        "£10",
    )];
    let third = plan_question(
        question,
        &proposal,
        &fields,
        &evidence,
        &committed,
        &budget(2, 2, 2),
    )
    .unwrap();
    assert!(third.subquestions[0].resolved);
    assert!(!third.subquestions[1].resolved);
    assert_eq!(third.intents.len(), 1);
    assert_eq!(third.intents[0].query, Query::field("record.owner"));
    assert_eq!(third.gaps.len(), 1);
    assert!(third.gaps[0].contains("sq2"));

    let stopped = plan_question(
        question,
        &proposal,
        &fields,
        &evidence,
        &committed,
        &budget(0, 2, 2),
    )
    .unwrap();
    assert!(stopped.intents.is_empty());
    assert!(
        stopped
            .gaps
            .iter()
            .any(|gap| gap.contains("search budget exhausted"))
    );
}
