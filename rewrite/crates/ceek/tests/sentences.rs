//! Checkable presented statements: per-statement locators, actual quotes,
//! holder rulings, conflicts, unverifiable portions and missing coverage.
use ceek_corpus::graph::{
    GraphOutput, GraphReader, ProposedDecisions, ProposedEntity, ProposedHolder, ProposedRelation,
    ProposedSpeaker,
};
use ceek_corpus::{Recipe, Snapshot, Store};
use ceek_evidence::sentences::{
    Conflict, Portion, Reopening, RulingVerdict, Rulings, Statement, assess, check_holder,
    check_relation, check_speaker, correction, falsifications,
};
use ceek_records::{EvidenceLocator, Finding, Kinds, QuoteLocator, TypedEdge};
use corpus_protocol::{
    Citation, CitationCheck, Document, Fact, Query, Read, Refusal, SemanticSupport,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::tempdir;

const RECORDS: &[(&str, &str, &str)] = &[
    (
        "doc-a",
        "Record A: cost £10. note alpha.",
        "https://example.test/shared.md",
    ),
    (
        "doc-b",
        "Record B: cost £20. note alpha.",
        "https://example.test/b.md",
    ),
    (
        "doc-c",
        "Record C: cost £10. note gamma.",
        "https://example.test/c.md",
    ),
    (
        "doc-d",
        "Record D: cost £10. note delta.",
        "https://example.test/shared.md",
    ),
    (
        "doc-e",
        "Record E: cost £30. note epsilon.",
        "https://example.test/e.md",
    ),
];

fn write_records(dir: &Path) -> PathBuf {
    let path = dir.join("records.jsonl");
    let mut body = String::new();
    for (id, content, url) in RECORDS {
        let line = json!({ "id": id, "content": content, "url": url });
        body.push_str(&serde_json::to_string(&line).unwrap());
        body.push('\n');
    }
    fs::write(&path, body).unwrap();
    path
}

fn rules_recipe(dir: &Path, deferred: &[&str]) -> Recipe {
    let recipe_path = dir.join("rules.json");
    fs::write(
        &recipe_path,
        serde_json::to_vec(&json!({
            "corpus": "sentences-rules",
            "scope": "Synthetic rules statements",
            "custody": "Personal",
            "split_headings": false,
            "ontology": { "fields": { "record.cost": "One", "record.note": "Many" } },
            "rules": [
                {
                    "field": "record.cost",
                    "pattern": "cost (?<value>£[0-9]+)",
                    "subject": "record"
                },
                {
                    "field": "record.note",
                    "pattern": "note (?<value>[a-z]+)",
                    "subject": "record"
                }
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    let mut recipe = Recipe::load(&recipe_path).unwrap();
    for name in deferred {
        recipe.deferred.insert((*name).to_string());
    }
    recipe
}

fn graph_recipe(dir: &Path, deferred: &[&str]) -> Recipe {
    let recipe_path = dir.join("graph.json");
    fs::write(
        &recipe_path,
        serde_json::to_vec(&json!({
            "corpus": "sentences-graph",
            "scope": "Synthetic graph statements",
            "custody": "Personal",
            "split_headings": false,
            "ontology": { "fields": { "record.cost": "One", "record.note": "Many" } },
            "descriptions": {
                "record.cost": "Return the cost.",
                "record.note": "Return the note."
            }
        }))
        .unwrap(),
    )
    .unwrap();
    let mut recipe = Recipe::load(&recipe_path).unwrap();
    for name in deferred {
        recipe.deferred.insert((*name).to_string());
    }
    recipe
}

fn build_rules(dir: &Path, name: &str, deferred: &[&str]) -> Snapshot {
    let recipe = rules_recipe(dir, deferred);
    let records = write_records(dir);
    let docs = recipe.sources(&records).unwrap();
    Store::new(dir.join(name)).build(&recipe, docs).unwrap()
}

fn kinds() -> Kinds {
    Kinds {
        subjects: ["person", "work"].into_iter().map(String::from).collect(),
        relations: ["rejects", "mentions"]
            .into_iter()
            .map(String::from)
            .collect(),
        single_valued: ["mentions"].into_iter().map(String::from).collect(),
    }
}

fn entity(id: &str, subject: &str, kind: &str, name: &str) -> ProposedEntity {
    ProposedEntity {
        id: id.into(),
        subject: subject.into(),
        kind: kind.into(),
        name: name.into(),
        supersedes: None,
    }
}

fn quote(doc: &Document, text: &str) -> EvidenceLocator {
    let byte = doc.text.find(text).expect("quote in document");
    let start = doc.text[..byte].chars().count();
    let end = start + text.chars().count();
    EvidenceLocator::Quote(QuoteLocator {
        document: doc.id.clone(),
        start,
        end,
        quote: text.into(),
    })
}

fn finding(doc: &Document, span: &str, field: &str, subject: &str, value: &str) -> Finding {
    let byte = doc.text.find(span).expect("span in document");
    let start = doc.text[..byte].chars().count();
    Finding {
        fact: Fact {
            subject: subject.into(),
            field: field.into(),
            value: value.into(),
        },
        start,
        end: start + span.chars().count(),
    }
}

struct Scripted;

impl GraphReader for Scripted {
    fn read(&self, doc: &Document) -> Result<GraphOutput, Refusal> {
        match doc.id.as_str() {
            "doc-a" => Ok(GraphOutput {
                findings: vec![finding(doc, "cost £10", "record.cost", "record", "£10")],
                decisions: ProposedDecisions {
                    entities: vec![
                        entity("e-ada", "person:ada", "person", "Ada"),
                        entity("e-bo", "person:bo", "person", "Bo"),
                        entity("e-offa", "work:offa", "work", "Offa"),
                    ],
                    holders: vec![ProposedHolder {
                        id: "h-claim-a".into(),
                        subject: "person:ada".into(),
                        claim: "claim-a".into(),
                        evidence: quote(doc, "cost £10"),
                        supersedes: None,
                    }],
                    relations: vec![ProposedRelation {
                        id: "r-reject".into(),
                        edge: TypedEdge {
                            kind: "rejects".into(),
                            from: "person:bo".into(),
                            to: "work:offa".into(),
                        },
                        evidence: quote(doc, "Record A"),
                        supersedes: None,
                    }],
                    ..Default::default()
                },
            }),
            "doc-b" => Ok(GraphOutput {
                findings: vec![finding(doc, "cost £20", "record.cost", "record", "£20")],
                decisions: ProposedDecisions {
                    holders: vec![ProposedHolder {
                        id: "h-claim-b".into(),
                        subject: "person:bo".into(),
                        claim: "claim-b".into(),
                        evidence: quote(doc, "cost £20"),
                        supersedes: None,
                    }],
                    ..Default::default()
                },
            }),
            "doc-c" => Ok(GraphOutput {
                findings: vec![finding(doc, "cost £10", "record.cost", "record", "£10")],
                decisions: ProposedDecisions {
                    speakers: vec![ProposedSpeaker {
                        id: "s-sentence-1".into(),
                        subject: "person:ada".into(),
                        statement: "sentence-1".into(),
                        evidence: quote(doc, "cost £10"),
                        supersedes: None,
                    }],
                    relations: vec![ProposedRelation {
                        id: "r-mention".into(),
                        edge: TypedEdge {
                            kind: "mentions".into(),
                            from: "person:ada".into(),
                            to: "person:bo".into(),
                        },
                        evidence: quote(doc, "Record C"),
                        supersedes: None,
                    }],
                    ..Default::default()
                },
            }),
            "doc-d" => Ok(GraphOutput {
                findings: vec![finding(doc, "cost £10", "record.cost", "record", "£10")],
                decisions: ProposedDecisions::default(),
            }),
            "doc-e" => Ok(GraphOutput {
                findings: vec![finding(doc, "cost £30", "record.cost", "record", "£30")],
                decisions: ProposedDecisions::default(),
            }),
            _ => Ok(GraphOutput::default()),
        }
    }
}

fn build_graph(dir: &Path, name: &str, deferred: &[&str]) -> Snapshot {
    let recipe = graph_recipe(dir, deferred);
    let records = write_records(dir);
    let docs = recipe.sources(&records).unwrap();
    Store::new(dir.join(name))
        .build_with_graph_reader(
            &recipe,
            docs,
            &Scripted,
            "scripted-sentences/1".into(),
            kinds(),
        )
        .unwrap()
}

struct SnapshotRulings<'a> {
    snapshot: &'a Snapshot,
    graph: bool,
}

impl Rulings for SnapshotRulings<'_> {
    fn graph_recorded(&self) -> bool {
        self.graph
    }

    fn declares_relation(&self, kind: &str) -> bool {
        self.snapshot.kinds().relations.contains(kind)
    }

    fn read_documents(&self) -> Vec<String> {
        self.snapshot
            .documents()
            .iter()
            .filter(|doc| !self.snapshot.recipe().deferred.contains(&doc.id))
            .map(|doc| doc.id.clone())
            .collect()
    }

    fn missing_documents(&self) -> Vec<String> {
        self.snapshot
            .documents()
            .iter()
            .filter(|doc| self.snapshot.recipe().deferred.contains(&doc.id))
            .map(|doc| doc.id.clone())
            .collect()
    }

    fn holders_of(&self, claim: &str) -> Vec<String> {
        self.snapshot
            .identity()
            .holders_of(claim)
            .into_iter()
            .map(String::from)
            .collect()
    }

    fn speakers_of(&self, statement: &str) -> Vec<String> {
        self.snapshot
            .identity()
            .speakers_of(statement)
            .into_iter()
            .map(String::from)
            .collect()
    }

    fn edges_from(&self, kind: &str, from: &str) -> Vec<String> {
        self.snapshot
            .identity()
            .edges_from(kind, from)
            .into_iter()
            .map(|relation| relation.edge.to.clone())
            .collect()
    }
}

fn cite(snapshot: &Snapshot, field: &str, document: &str) -> Citation {
    snapshot
        .query(&Query::field(field))
        .unwrap()
        .rows
        .into_iter()
        .find(|row| row.cite.document == document)
        .unwrap_or_else(|| panic!("no {field} row in {document}"))
        .cite
}

fn fact(field: &str, value: &str) -> Fact {
    Fact {
        subject: "record".into(),
        field: field.into(),
        value: value.into(),
    }
}

fn statement(
    text: &str,
    claim: Option<Fact>,
    claim_id: Option<&str>,
    holder: Option<&str>,
    witnesses: Vec<Citation>,
) -> Statement {
    Statement {
        text: text.into(),
        claim,
        claim_id: claim_id.map(String::from),
        holder: holder.map(String::from),
        witnesses,
    }
}

#[test]
fn nine_synthetic_statements_return_locators_quotes_conflicts_and_coverage() {
    let dir = tempdir().unwrap();
    let snapshot = build_rules(dir.path(), "full", &[]);
    let rulings = SnapshotRulings {
        snapshot: &snapshot,
        graph: false,
    };
    let cost_a = cite(&snapshot, "record.cost", "doc-a");
    let cost_c = cite(&snapshot, "record.cost", "doc-c");
    let cost_d = cite(&snapshot, "record.cost", "doc-d");
    let note_b = cite(&snapshot, "record.note", "doc-b");
    assert_eq!(snapshot.reopen(&cost_a).unwrap().quote, "cost £10");
    let mut altered = cost_a.clone();
    altered.quote_hash = format!("{:x}", Sha256::digest("cost £999".as_bytes()));
    let statements = vec![
        statement(
            "Ada recorded cost £10.",
            Some(fact("record.cost", "£10")),
            None,
            None,
            vec![cost_a.clone()],
        ),
        statement(
            "Two records agree on cost £10.",
            Some(fact("record.cost", "£10")),
            None,
            None,
            vec![cost_a.clone(), cost_c.clone()],
        ),
        statement(
            "A repeated origin still says cost £10.",
            Some(fact("record.cost", "£10")),
            None,
            None,
            vec![cost_a.clone(), cost_d.clone()],
        ),
        statement(
            "An altered quote claims cost £10.",
            Some(fact("record.cost", "£10")),
            None,
            None,
            vec![altered.clone()],
        ),
        statement(
            "Record A cost £20.",
            Some(fact("record.cost", "£20")),
            None,
            None,
            vec![cost_a.clone()],
        ),
        statement(
            "Record B note beta.",
            Some(fact("record.note", "beta")),
            None,
            None,
            vec![note_b.clone()],
        ),
        statement(
            "One good and one altered witness.",
            Some(fact("record.cost", "£10")),
            None,
            None,
            vec![cost_a.clone(), altered.clone()],
        ),
        statement(
            "An uncited statement.",
            Some(fact("record.cost", "£10")),
            None,
            None,
            vec![],
        ),
        statement(
            "Ada holds claim-a.",
            Some(fact("record.cost", "£10")),
            Some("claim-a"),
            Some("person:ada"),
            vec![cost_a.clone()],
        ),
    ];

    let assessment = assess(&snapshot, &rulings, &statements);
    assert_eq!(assessment.at, *snapshot.reference());
    assert_eq!(assessment.statements.len(), 9);
    assert!(assessment.missing_coverage.is_empty());

    let s0 = &assessment.statements[0];
    assert_eq!(s0.locators, vec![cost_a.clone()]);
    assert_eq!(s0.reopening, Reopening::Reopened);
    assert_eq!(s0.support, SemanticSupport::Supported);
    assert_eq!(s0.witnesses[0].citation, CitationCheck::Reopened);
    assert_eq!(s0.witnesses[0].quote.as_deref(), Some("cost £10"));
    assert_eq!(
        s0.witnesses[0].origin.as_deref(),
        Some("https://example.test/shared.md")
    );
    assert!(s0.witnesses[0].independent);
    assert_eq!(s0.corroboration.independent, 1);
    assert!(s0.conflicts.is_empty());
    assert!(s0.unverifiable.is_empty());

    let s1 = &assessment.statements[1];
    assert_eq!(s1.support, SemanticSupport::Supported);
    assert_eq!(s1.corroboration.independent, 2);
    assert_eq!(s1.corroboration.origins.len(), 2);
    assert!(s1.corroboration.duplicates.is_empty());
    assert!(s1.witnesses.iter().all(|witness| witness.independent));

    let s2 = &assessment.statements[2];
    assert_eq!(s2.support, SemanticSupport::Supported);
    assert_eq!(s2.corroboration.independent, 1);
    assert_eq!(s2.corroboration.duplicates.len(), 1);
    assert_eq!(s2.corroboration.duplicates[0].witness, 1);
    assert_eq!(s2.corroboration.duplicates[0].of, 0);
    assert_eq!(s2.witnesses[1].duplicate_of, Some(0));
    assert!(!s2.witnesses[1].independent);

    let s3 = &assessment.statements[3];
    assert_eq!(s3.reopening, Reopening::Failed { total: 1 });
    assert!(matches!(
        s3.witnesses[0].citation,
        CitationCheck::Invalid(_)
    ));
    assert_eq!(s3.witnesses[0].quote, None);
    assert_eq!(s3.support, SemanticSupport::Unassessed);
    assert!(
        s3.conflicts
            .iter()
            .any(|c| matches!(c, Conflict::CitationInvalid { witness: 0, .. }))
    );
    assert!(
        s3.unverifiable
            .iter()
            .any(|u| u.portion == Portion::Witness(0))
    );

    let s4 = &assessment.statements[4];
    assert_eq!(s4.witnesses[0].citation, CitationCheck::Reopened);
    assert_eq!(s4.support, SemanticSupport::Contradicted);
    assert_eq!(s4.witnesses[0].quote.as_deref(), Some("cost £10"));
    assert!(s4.conflicts.iter().any(|c| matches!(
        c,
        Conflict::ValueContradicted {
            witness: 0,
            asserted,
            found
        } if asserted.value == "£20" && found.iter().any(|f| f.value == "£10")
    )));

    let s5 = &assessment.statements[5];
    assert_eq!(s5.witnesses[0].citation, CitationCheck::Reopened);
    assert_eq!(s5.support, SemanticSupport::Unknown);
    assert!(s5.conflicts.is_empty());
    assert!(
        s5.unverifiable
            .iter()
            .any(|u| u.portion == Portion::Witness(0))
    );

    let s6 = &assessment.statements[6];
    assert_eq!(
        s6.reopening,
        Reopening::Partial {
            reopened: 1,
            total: 2
        }
    );
    assert_eq!(s6.support, SemanticSupport::Supported);
    assert!(
        s6.conflicts
            .iter()
            .any(|c| matches!(c, Conflict::CitationInvalid { witness: 1, .. }))
    );
    assert_eq!(s6.corroboration.independent, 1);

    let s7 = &assessment.statements[7];
    assert_eq!(s7.reopening, Reopening::NoWitnesses);
    assert_eq!(s7.support, SemanticSupport::Unassessed);
    assert!(
        s7.unverifiable
            .iter()
            .any(|u| u.portion == Portion::Support)
    );

    let s8 = &assessment.statements[8];
    let holder = s8.holder.as_ref().expect("holder check");
    assert!(matches!(holder.verdict, RulingVerdict::Unverifiable(_)));
    assert!(!matches!(
        holder.verdict,
        RulingVerdict::Confirmed | RulingVerdict::Swapped { .. } | RulingVerdict::Absent
    ));
    assert!(s8.unverifiable.iter().any(|u| u.portion == Portion::Holder));
    assert!(!s8.conflicts.iter().any(|c| matches!(
        c,
        Conflict::HolderMismatch { .. } | Conflict::HolderAbsent { .. }
    )));
}

#[test]
fn holders_and_relations_are_checked_against_graph_rulings() {
    let dir = tempdir().unwrap();
    let snapshot = build_graph(dir.path(), "graph", &[]);
    let rulings = SnapshotRulings {
        snapshot: &snapshot,
        graph: true,
    };
    let cost_a = cite(&snapshot, "record.cost", "doc-a");
    let statements = vec![
        statement(
            "Ada holds claim-a.",
            Some(fact("record.cost", "£10")),
            Some("claim-a"),
            Some("person:ada"),
            vec![cost_a.clone()],
        ),
        statement(
            "Bo holds claim-a.",
            Some(fact("record.cost", "£10")),
            Some("claim-a"),
            Some("person:bo"),
            vec![cost_a.clone()],
        ),
        statement(
            "Ada holds claim-none.",
            Some(fact("record.cost", "£10")),
            Some("claim-none"),
            Some("person:ada"),
            vec![cost_a.clone()],
        ),
        statement(
            "Ada holds without a claim id.",
            Some(fact("record.cost", "£10")),
            None,
            Some("person:ada"),
            vec![cost_a.clone()],
        ),
    ];
    let assessment = assess(&snapshot, &rulings, &statements);

    let confirmed = assessment.statements[0].holder.as_ref().unwrap();
    assert_eq!(confirmed.verdict, RulingVerdict::Confirmed);
    assert_eq!(
        confirmed.documents_read,
        ["doc-a", "doc-b", "doc-c", "doc-d", "doc-e"]
    );
    assert!(confirmed.missing_documents.is_empty());
    assert_eq!(assessment.statements[0].support, SemanticSupport::Unknown);
    assert!(
        assessment.statements[0]
            .unverifiable
            .iter()
            .any(|u| u.portion == Portion::Witness(0))
    );

    let swapped = assessment.statements[1].holder.as_ref().unwrap();
    assert_eq!(
        swapped.verdict,
        RulingVerdict::Swapped {
            claimed: "person:bo".into(),
            actual: vec!["person:ada".into()]
        }
    );
    assert!(assessment.statements[1].conflicts.iter().any(|c| matches!(
        c,
        Conflict::HolderMismatch { claimed, actual }
            if claimed == "person:bo" && actual == &vec!["person:ada".to_string()]
    )));

    let absent = assessment.statements[2].holder.as_ref().unwrap();
    assert_eq!(absent.verdict, RulingVerdict::Absent);
    assert!(assessment.statements[2].conflicts.iter().any(|c| matches!(
        c,
        Conflict::HolderAbsent { claimed } if claimed == "person:ada"
    )));

    let missing_id = assessment.statements[3].holder.as_ref().unwrap();
    assert!(matches!(missing_id.verdict, RulingVerdict::Unverifiable(_)));
    assert!(
        assessment.statements[3]
            .unverifiable
            .iter()
            .any(|u| u.portion == Portion::Holder)
    );

    let relation = check_relation(&rulings, "rejects", "person:bo", "work:offa").unwrap();
    assert_eq!(relation.verdict, RulingVerdict::Confirmed);
    let swapped_relation = check_relation(&rulings, "rejects", "person:bo", "work:other").unwrap();
    assert_eq!(
        swapped_relation.verdict,
        RulingVerdict::Swapped {
            claimed: "work:other".into(),
            actual: vec!["work:offa".into()]
        }
    );
    let absent_relation = check_relation(&rulings, "rejects", "person:ada", "work:offa").unwrap();
    assert_eq!(absent_relation.verdict, RulingVerdict::Absent);
    let refusal =
        check_relation(&rulings, "undeclared-kind", "person:ada", "work:offa").unwrap_err();
    assert!(
        matches!(refusal, Refusal::Unknown(ref kind) if kind == "undeclared-kind"),
        "{refusal}"
    );
    assert_eq!(
        check_speaker(&rulings, "sentence-1", "person:ada").verdict,
        RulingVerdict::Confirmed
    );
    assert_eq!(
        check_speaker(&rulings, "sentence-1", "person:bo").verdict,
        RulingVerdict::Swapped {
            claimed: "person:bo".into(),
            actual: vec!["person:ada".into()]
        }
    );
    assert_eq!(
        check_speaker(&rulings, "unknown", "person:ada").verdict,
        RulingVerdict::Absent
    );

    let v1 = build_rules(dir.path(), "v1", &[]);
    let v1_rulings = SnapshotRulings {
        snapshot: &v1,
        graph: false,
    };
    let v1_check = check_holder(&v1_rulings, "claim-a", "person:bo");
    assert!(matches!(v1_check.verdict, RulingVerdict::Unverifiable(_)));
}

#[test]
fn partial_reads_report_missing_coverage_and_unread_documents() {
    let dir = tempdir().unwrap();
    let full = build_rules(dir.path(), "full", &[]);
    let partial = build_rules(dir.path(), "partial", &["doc-e"]);
    let partial_rulings = SnapshotRulings {
        snapshot: &partial,
        graph: false,
    };
    let cost_a = cite(&partial, "record.cost", "doc-a");
    let cost_e = cite(&full, "record.cost", "doc-e");
    let statements = vec![
        statement(
            "Two records, one unread.",
            Some(fact("record.cost", "£10")),
            None,
            None,
            vec![cost_a.clone(), cost_e.clone()],
        ),
        statement(
            "Only the unread record.",
            Some(fact("record.cost", "£30")),
            None,
            None,
            vec![cost_e.clone()],
        ),
    ];
    let assessment = assess(&partial, &partial_rulings, &statements);
    assert_eq!(assessment.missing_coverage, ["doc-e"]);

    let first = &assessment.statements[0];
    assert_eq!(
        first.reopening,
        Reopening::Partial {
            reopened: 1,
            total: 2
        }
    );
    assert_eq!(first.support, SemanticSupport::Supported);
    assert_eq!(first.missing_coverage, ["doc-e"]);
    assert!(
        first
            .conflicts
            .iter()
            .any(|c| matches!(c, Conflict::CitationInvalid { witness: 1, .. }))
    );
    assert!(
        first
            .unverifiable
            .iter()
            .any(|u| u.portion == Portion::Witness(1))
    );
    assert_eq!(first.corroboration.independent, 1);

    let second = &assessment.statements[1];
    assert_eq!(second.reopening, Reopening::Failed { total: 1 });
    assert_eq!(second.support, SemanticSupport::Unassessed);
    assert_eq!(second.missing_coverage, ["doc-e"]);
    assert!(
        second
            .unverifiable
            .iter()
            .any(|u| u.portion == Portion::Support)
    );

    let graph = build_graph(dir.path(), "graph-partial", &["doc-e"]);
    let graph_rulings = SnapshotRulings {
        snapshot: &graph,
        graph: true,
    };
    let check = check_holder(&graph_rulings, "claim-none", "person:ada");
    assert_eq!(check.documents_read, ["doc-a", "doc-b", "doc-c", "doc-d"]);
    assert_eq!(check.missing_documents, ["doc-e"]);
    assert_eq!(
        check.verdict,
        RulingVerdict::Unverifiable("unread documents: doc-e".into())
    );
    let confirmed = check_holder(&graph_rulings, "claim-a", "person:ada");
    assert_eq!(confirmed.verdict, RulingVerdict::Confirmed);
    assert_eq!(confirmed.missing_documents, ["doc-e"]);
}

#[test]
fn corrections_and_falsifications_leave_evidence_unchanged() {
    let dir = tempdir().unwrap();
    let snapshot = build_rules(dir.path(), "full", &[]);
    let rulings = SnapshotRulings {
        snapshot: &snapshot,
        graph: false,
    };
    let cost_a = cite(&snapshot, "record.cost", "doc-a");
    let statements = vec![
        statement(
            "Record A cost £20.",
            Some(fact("record.cost", "£20")),
            None,
            None,
            vec![cost_a.clone()],
        ),
        statement(
            "Record A cost £10.",
            Some(fact("record.cost", "£10")),
            None,
            None,
            vec![cost_a.clone()],
        ),
    ];
    let assessment = assess(&snapshot, &rulings, &statements);
    let before_assessment = assessment.clone();
    let before_statements = statements.clone();

    let records = falsifications(&assessment);
    assert_eq!(records.len(), 1);
    let falsification = &records[0];
    assert_eq!(falsification.statement, 0);
    assert_eq!(falsification.text, "Record A cost £20.");
    assert_eq!(falsification.witness, cost_a);
    assert_eq!(falsification.quote, "cost £10");
    assert_eq!(falsification.asserted, fact("record.cost", "£20"));
    assert_eq!(falsification.found, vec![fact("record.cost", "£10")]);

    let record = correction(
        1,
        &statements[1],
        "Record A cost £10, corrected.",
        "clear wording",
        vec![cost_a.clone()],
    );
    assert_eq!(record.statement, 1);
    assert_eq!(record.previous, "Record A cost £10.");
    assert_eq!(record.corrected, "Record A cost £10, corrected.");
    assert_eq!(record.reason, "clear wording");
    assert_eq!(record.witnesses, vec![cost_a]);

    assert_eq!(assessment, before_assessment);
    assert_eq!(statements, before_statements);
}
