//! Model readings and relations are admitted with exact sources, reader and
//! ontology version, then reopen without a model. Deferred records stay out of
//! coverage, stale decisions refuse, and disagreements retain both sides.
//! A graph root refuses a write that would drop its rulings, and a subset
//! keeps the rulings of the documents it copies or is refused.
use ceek_corpus::graph::{
    GraphOutput, GraphReader, ProposedAlias, ProposedDecisions, ProposedEntity, ProposedHolder,
    ProposedRelation, ProposedSpeaker,
};
use ceek_corpus::{Recipe, Snapshot, Store};
use ceek_records::{
    EvidenceLocator, FieldLocator, Finding, Kinds, NameResolution, QuoteLocator, TypedEdge,
};
use corpus_protocol::{CorpusRef, Document, Fact, Query, Read, Refusal, Status};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
};
use tempfile::tempdir;

const NOTES: &str = "# Catalogue entry 1 — Offa gold dinar\n\nA gold dinar of Offa. The catalogue states the holder as Offa.\n\n# Catalogue entry 2 — Coenwulf silver penny\n\nA silver penny of Coenwulf. A later note rejects the old attribution.\n\n# Research note 2024 — Ada and Bo\n\nAda and Bo disagree about the Offa dinar. Bo rejects the reading.\n";
const DEFERRED: &str = "# Catalogue entry 3 — Deferred gold\n\nA gold coin not yet read.\n";

fn recipe() -> Recipe {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/wessex/model.json");
    Recipe::load(&path).unwrap()
}

fn source_dir(dir: &Path) -> PathBuf {
    let source = dir.join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("notes.md"), NOTES).unwrap();
    fs::write(source.join("deferred.md"), DEFERRED).unwrap();
    source
}

fn docs(recipe: &Recipe, dir: &Path) -> Vec<Document> {
    let mut docs = recipe.sources(&source_dir(dir)).unwrap();
    for doc in &mut docs {
        if doc.id == "notes.md#0001" {
            doc.metadata.insert("owner".into(), "Ada".into());
        }
    }
    docs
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

fn finding(doc: &Document, field: &str, subject: &str, value: &str) -> Finding {
    let byte = doc.text.find(value).expect("value in document");
    let start = doc.text[..byte].chars().count();
    Finding {
        fact: Fact {
            subject: subject.into(),
            field: field.into(),
            value: value.into(),
        },
        start,
        end: start + value.chars().count(),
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

struct Scripted {
    calls: Cell<usize>,
}

impl GraphReader for Scripted {
    fn read(&self, doc: &Document) -> Result<GraphOutput, Refusal> {
        self.calls.set(self.calls.get() + 1);
        match doc.id.as_str() {
            "notes.md#0001" => Ok(GraphOutput {
                findings: vec![finding(
                    doc,
                    "coin.material",
                    "Offa gold dinar, Wessex Down 1",
                    "gold",
                )],
                decisions: ProposedDecisions {
                    entities: vec![
                        entity("e-ada", "person:ada", "person", "Ada"),
                        entity("e-ada2", "person:ada2", "person", "Ada"),
                        entity("e-bo", "person:bo", "person", "Bo"),
                        entity("e-offa", "work:offa", "work", "Offa dinar"),
                    ],
                    aliases: vec![
                        ProposedAlias {
                            id: "a-old".into(),
                            subject: "person:ada".into(),
                            alias: "Old Ada".into(),
                            supersedes: None,
                        },
                        ProposedAlias {
                            id: "a-ada".into(),
                            subject: "person:ada".into(),
                            alias: "A. Ada".into(),
                            supersedes: Some("a-old".into()),
                        },
                    ],
                    holders: vec![ProposedHolder {
                        id: "h-offa".into(),
                        subject: "person:ada".into(),
                        claim: "claim-offa".into(),
                        evidence: EvidenceLocator::Field(FieldLocator {
                            document: doc.id.clone(),
                            field: "owner".into(),
                            value: "Ada".into(),
                        }),
                        supersedes: None,
                    }],
                    ..Default::default()
                },
            }),
            "notes.md#0002" => Ok(GraphOutput {
                findings: vec![finding(
                    doc,
                    "coin.material",
                    "Coenwulf silver penny, Wessex Down 2",
                    "silver",
                )],
                decisions: ProposedDecisions::default(),
            }),
            "notes.md#0003" => Ok(GraphOutput {
                findings: vec![],
                decisions: ProposedDecisions {
                    speakers: vec![
                        ProposedSpeaker {
                            id: "s-ada".into(),
                            subject: "person:ada".into(),
                            statement: "disagree-1".into(),
                            evidence: quote(doc, "Ada and Bo disagree about the Offa dinar."),
                            supersedes: None,
                        },
                        ProposedSpeaker {
                            id: "s-bo".into(),
                            subject: "person:bo".into(),
                            statement: "reject-1".into(),
                            evidence: quote(doc, "Bo rejects the reading."),
                            supersedes: None,
                        },
                    ],
                    relations: vec![
                        ProposedRelation {
                            id: "r-reject".into(),
                            edge: TypedEdge {
                                kind: "rejects".into(),
                                from: "person:bo".into(),
                                to: "work:offa".into(),
                            },
                            evidence: quote(doc, "Bo rejects the reading."),
                            supersedes: None,
                        },
                        ProposedRelation {
                            id: "r-mention-bo".into(),
                            edge: TypedEdge {
                                kind: "mentions".into(),
                                from: "person:ada".into(),
                                to: "person:bo".into(),
                            },
                            evidence: quote(doc, "Ada and Bo disagree about the Offa dinar."),
                            supersedes: None,
                        },
                        ProposedRelation {
                            id: "r-mention-offa".into(),
                            edge: TypedEdge {
                                kind: "mentions".into(),
                                from: "person:ada".into(),
                                to: "work:offa".into(),
                            },
                            evidence: quote(doc, "Bo rejects the reading."),
                            supersedes: None,
                        },
                    ],
                    ..Default::default()
                },
            }),
            _ => Ok(GraphOutput::default()),
        }
    }
}

#[test]
fn graph_readings_relations_and_identity_reopen_without_a_model() {
    let temp = tempdir().unwrap();
    let recipe = recipe();
    let docs = docs(&recipe, temp.path());
    let store = Store::new(temp.path().join("store"));
    let reader = Scripted {
        calls: Cell::new(0),
    };
    let snapshot = store
        .build_with_graph_reader(&recipe, docs, &reader, "scripted/1".into(), kinds())
        .unwrap();
    assert_eq!(reader.calls.get(), 4);
    assert_eq!(snapshot.identity().at, *snapshot.reference());

    let id = snapshot.identity();
    assert_eq!(
        id.resolve_name("A. Ada"),
        NameResolution::Unique("person:ada".into())
    );
    assert_eq!(
        id.resolve_name("Ada"),
        NameResolution::Ambiguous(vec!["person:ada".into(), "person:ada2".into()])
    );
    assert_eq!(id.resolve_name("Old Ada"), NameResolution::Unknown);
    assert_eq!(id.aliases.len(), 1);
    assert_eq!(id.superseded.len(), 1);
    assert_eq!(id.holders_of("claim-offa"), ["person:ada"]);
    assert_eq!(id.speakers_of("disagree-1"), ["person:ada"]);
    assert!(
        id.speakers_of("unattributed").is_empty(),
        "an unresolved speaker stays unresolved"
    );

    let rejects = id.edges_from("rejects", "person:bo");
    assert_eq!(rejects.len(), 1);
    assert_eq!(rejects[0].edge.to, "work:offa");
    assert_eq!(
        snapshot.reopen_evidence(&rejects[0].evidence).unwrap(),
        "Bo rejects the reading."
    );
    let holder = id.holders.iter().find(|h| h.id == "h-offa").unwrap();
    assert_eq!(holder.evidence.quote(), None);
    assert_eq!(snapshot.reopen_evidence(&holder.evidence).unwrap(), "Ada");

    assert_eq!(id.edges_from("mentions", "person:ada").len(), 2);
    let dispute = id
        .disagreements
        .iter()
        .find(|d| d.about == "edge:mentions:person:ada")
        .unwrap();
    assert_eq!(dispute.subjects, ["person:bo", "work:offa"]);

    let gold = snapshot
        .query(&Query {
            value: Some("gold".into()),
            ..Query::field("coin.material")
        })
        .unwrap();
    assert_eq!(gold.status, Status::Stated);
    assert_eq!(gold.rows.len(), 1);
    assert!(
        snapshot
            .reopen(&gold.rows[0].cite)
            .unwrap()
            .quote
            .contains("gold")
    );
    let missing = snapshot
        .query(&Query {
            value: Some("bronze".into()),
            ..Query::field("coin.material")
        })
        .unwrap();
    assert_eq!(missing.status, Status::SearchedNotFound);
    assert_eq!(missing.coverage.examined.len(), 4);
    assert!(missing.coverage.missing.is_empty());

    let pack = temp.path().join("package");
    store.pack(snapshot.reference(), &pack).unwrap();
    let installed = Store::new(temp.path().join("installed"))
        .install(&pack, snapshot.reference())
        .unwrap();
    assert_eq!(installed.identity(), snapshot.identity());
    assert_eq!(installed.decisions(), snapshot.decisions());
    assert_eq!(installed.kinds(), snapshot.kinds());
    let rejects = installed.identity().edges_from("rejects", "person:bo");
    assert_eq!(
        installed.reopen_evidence(&rejects[0].evidence).unwrap(),
        "Bo rejects the reading."
    );
    assert_eq!(
        installed
            .query(&Query::field("coin.material"))
            .unwrap()
            .rows
            .len(),
        2
    );
}

#[test]
fn deferred_records_checkpoints_and_stale_decisions_stay_bounded() {
    let temp = tempdir().unwrap();
    let recipe = recipe();
    let docs = docs(&recipe, temp.path());
    let mut deferred = recipe.clone();
    deferred.deferred.insert("deferred.md#0001".into());
    let store = Store::new(temp.path().join("store"));
    let reader = Scripted {
        calls: Cell::new(0),
    };
    let a = store
        .build_with_graph_reader(
            &deferred,
            docs.clone(),
            &reader,
            "scripted/1".into(),
            kinds(),
        )
        .unwrap();
    assert_eq!(reader.calls.get(), 3);
    let answer = a.query(&Query::field("coin.material")).unwrap();
    assert_eq!(
        answer.coverage.examined,
        ["notes.md#0001", "notes.md#0002", "notes.md#0003"]
    );
    assert_eq!(answer.coverage.missing, ["deferred.md#0001"]);

    let b = store
        .build_with_graph_reader(
            &deferred,
            docs.clone(),
            &reader,
            "scripted/1".into(),
            kinds(),
        )
        .unwrap();
    assert_eq!(reader.calls.get(), 3, "both checkpoints were reused");
    assert_eq!(a.reference(), b.reference());

    let mut changed = docs.clone();
    changed
        .iter_mut()
        .find(|d| d.id == "notes.md#0002")
        .unwrap()
        .text
        .push_str("\nExtra note.\n");
    let c = store
        .build_with_graph_reader(&deferred, changed, &reader, "scripted/1".into(), kinds())
        .unwrap();
    assert_eq!(
        reader.calls.get(),
        4,
        "only the changed document was reread"
    );
    assert_ne!(c.reference(), a.reference());

    let pin = a
        .query(&Query::field("coin.material"))
        .unwrap()
        .rows
        .iter()
        .find(|r| r.cite.document == "notes.md#0002")
        .unwrap()
        .cite
        .clone();
    assert!(
        c.reopen(&pin).is_err(),
        "old reading is stale at the new pin"
    );
    assert!(
        a.reopen(&pin).is_ok(),
        "old snapshot still opens its own reading"
    );

    let stale = c.admit_decisions(a.decisions(), a.kinds()).unwrap_err();
    assert!(matches!(stale, Refusal::Invalid(_)), "{stale}");
    assert!(a.admit_decisions(a.decisions(), a.kinds()).is_ok());
}

struct BadReader<F>(F);

impl<F: Fn(&Document) -> Result<GraphOutput, Refusal>> GraphReader for BadReader<F> {
    fn read(&self, doc: &Document) -> Result<GraphOutput, Refusal> {
        (self.0)(doc)
    }
}

fn try_build(
    temp: &Path,
    name: &str,
    recipe: &Recipe,
    docs: &[Document],
    kinds: Kinds,
    f: impl Fn(&Document) -> Result<GraphOutput, Refusal>,
) -> anyhow::Result<Snapshot> {
    let store = Store::new(temp.join(name));
    let reader = BadReader(f);
    store.build_with_graph_reader(recipe, docs.to_vec(), &reader, "bad/1".into(), kinds)
}

#[test]
fn mismatched_quotes_unbound_proposals_and_unknown_kinds_are_refused() {
    let temp = tempdir().unwrap();
    let recipe = recipe();
    let docs = docs(&recipe, temp.path());
    let target = |doc: &Document| doc.id == "notes.md#0001";

    let err = try_build(temp.path(), "quote", &recipe, &docs, kinds(), |doc| {
        if !target(doc) {
            return Ok(GraphOutput::default());
        }
        Ok(GraphOutput {
            findings: vec![],
            decisions: ProposedDecisions {
                entities: vec![entity("e-ada", "person:ada", "person", "Ada")],
                speakers: vec![ProposedSpeaker {
                    id: "s-1".into(),
                    subject: "person:ada".into(),
                    statement: "stmt".into(),
                    evidence: EvidenceLocator::Quote(QuoteLocator {
                        document: doc.id.clone(),
                        start: 0,
                        end: "Nobody of the cable section".chars().count(),
                        quote: "Nobody of the cable section".into(),
                    }),
                    supersedes: None,
                }],
                ..Default::default()
            },
        })
    })
    .err()
    .unwrap();
    assert!(format!("{err:#}").contains("quote"), "{err:#}");

    let err = try_build(temp.path(), "wrong-doc", &recipe, &docs, kinds(), |doc| {
        if !target(doc) {
            return Ok(GraphOutput::default());
        }
        Ok(GraphOutput {
            findings: vec![],
            decisions: ProposedDecisions {
                entities: vec![entity("e-ada", "person:ada", "person", "Ada")],
                speakers: vec![ProposedSpeaker {
                    id: "s-1".into(),
                    subject: "person:ada".into(),
                    statement: "stmt".into(),
                    evidence: EvidenceLocator::Quote(QuoteLocator {
                        document: "notes.md#0002".into(),
                        start: 0,
                        end: "A gold dinar of Offa.".chars().count(),
                        quote: "A gold dinar of Offa.".into(),
                    }),
                    supersedes: None,
                }],
                ..Default::default()
            },
        })
    })
    .err()
    .unwrap();
    assert!(format!("{err:#}").contains("document"), "{err:#}");

    let err = try_build(temp.path(), "unbound", &recipe, &docs, kinds(), |doc| {
        if !target(doc) {
            return Ok(GraphOutput::default());
        }
        Ok(GraphOutput {
            findings: vec![],
            decisions: ProposedDecisions {
                entities: vec![entity("e-ada", "person:ada", "person", "Ada")],
                relations: vec![ProposedRelation {
                    id: "r-1".into(),
                    edge: TypedEdge {
                        kind: "rejects".into(),
                        from: "person:ada".into(),
                        to: "person:ghost".into(),
                    },
                    evidence: quote(doc, "A gold dinar of Offa."),
                    supersedes: None,
                }],
                ..Default::default()
            },
        })
    })
    .err()
    .unwrap();
    assert!(format!("{err:#}").contains("ghost"), "{err:#}");

    let err = try_build(temp.path(), "kind", &recipe, &docs, kinds(), |doc| {
        if !target(doc) {
            return Ok(GraphOutput::default());
        }
        Ok(GraphOutput {
            findings: vec![],
            decisions: ProposedDecisions {
                entities: vec![entity("e-ada", "person:ada", "spirit", "Ada")],
                ..Default::default()
            },
        })
    })
    .err()
    .unwrap();
    assert!(format!("{err:#}").contains("spirit"), "{err:#}");

    let err = try_build(temp.path(), "field", &recipe, &docs, kinds(), |doc| {
        if !target(doc) {
            return Ok(GraphOutput::default());
        }
        Ok(GraphOutput {
            findings: vec![],
            decisions: ProposedDecisions {
                entities: vec![entity("e-ada", "person:ada", "person", "Ada")],
                holders: vec![ProposedHolder {
                    id: "h-1".into(),
                    subject: "person:ada".into(),
                    claim: "claim".into(),
                    evidence: EvidenceLocator::Field(FieldLocator {
                        document: doc.id.clone(),
                        field: "owner".into(),
                        value: "Bo".into(),
                    }),
                    supersedes: None,
                }],
                ..Default::default()
            },
        })
    })
    .err()
    .unwrap();
    assert!(format!("{err:#}").contains("field"), "{err:#}");
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn digest(value: &impl Serialize) -> String {
    sha256(&serde_json::to_vec(value).unwrap())
}

#[derive(Serialize, Deserialize)]
struct TestManifest {
    version: u32,
    corpus: String,
    documents: String,
    recipe: String,
    reading: String,
    index: String,
    embed_space: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    graph: Option<String>,
}

fn forge(package: &Path, at: &CorpusRef, graph: &serde_json::Value) -> CorpusRef {
    let bytes = serde_json::to_vec(graph).unwrap();
    fs::write(package.join("graph.json"), &bytes).unwrap();
    let mut manifest: TestManifest =
        serde_json::from_slice(&fs::read(package.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(digest(&manifest), at.revision);
    manifest.graph = Some(sha256(&bytes));
    fs::write(
        package.join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    let mut next = at.clone();
    next.revision = digest(&manifest);
    next
}

fn graph_json(package: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(package.join("graph.json")).unwrap()).unwrap()
}

#[test]
fn tampered_graph_identity_coverage_and_readings_are_refused_on_reinstall() {
    let temp = tempdir().unwrap();
    let recipe = recipe();
    let docs = docs(&recipe, temp.path());
    let mut deferred = recipe.clone();
    deferred.deferred.insert("deferred.md#0001".into());
    let store = Store::new(temp.path().join("store"));
    let reader = Scripted {
        calls: Cell::new(0),
    };
    let snapshot = store
        .build_with_graph_reader(&deferred, docs, &reader, "scripted/1".into(), kinds())
        .unwrap();
    let at = snapshot.reference();
    let package = temp.path().join("package");
    store.pack(at, &package).unwrap();

    // Finding 3: an edited standing decision naming an unbound subject is
    // refused when the stored decisions are resolved again on reopen.
    let mut graph = graph_json(&package);
    let speaker = graph["documents"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|entry| {
            entry["decisions"]["speakers"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
        })
        .unwrap();
    speaker["decisions"]["speakers"][0]["subject"] = serde_json::json!("person:nobody");
    let forged = forge(&package, at, &graph);
    let err = Store::verify_package(&package, &forged).err().unwrap();
    assert!(format!("{err:#}").contains("person:nobody"), "{err:#}");
    let dest = Store::new(temp.path().join("dest"));
    assert!(dest.install(&package, &forged).is_err());
    assert!(dest.head().is_err());

    // A changed quote no longer matches the pinned source span.
    fs::remove_dir_all(&package).unwrap();
    store.pack(at, &package).unwrap();
    let mut graph = graph_json(&package);
    let speaker = graph["documents"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|entry| {
            entry["decisions"]["speakers"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
        })
        .unwrap();
    speaker["decisions"]["speakers"][0]["evidence"]["quote"]["quote"] =
        serde_json::json!("not in the pinned section");
    let forged = forge(&package, at, &graph);
    let err = Store::verify_package(&package, &forged).err().unwrap();
    assert!(format!("{err:#}").contains("quote"), "{err:#}");

    // A stale document record digest in the graph layer is refused.
    fs::remove_dir_all(&package).unwrap();
    store.pack(at, &package).unwrap();
    let mut graph = graph_json(&package);
    graph["documents"][0]["record"] = serde_json::json!("stale");
    let forged = forge(&package, at, &graph);
    let err = Store::verify_package(&package, &forged).err().unwrap();
    assert!(format!("{err:#}").contains("stale"), "{err:#}");

    // Unsupported coverage: an entry for a deferred document is refused.
    fs::remove_dir_all(&package).unwrap();
    store.pack(at, &package).unwrap();
    let mut graph = graph_json(&package);
    let mut extra = graph["documents"][0].clone();
    extra["document"] = serde_json::json!("deferred.md#0001");
    graph["documents"].as_array_mut().unwrap().push(extra);
    let forged = forge(&package, at, &graph);
    let err = Store::verify_package(&package, &forged).err().unwrap();
    assert!(format!("{err:#}").contains("graph coverage"), "{err:#}");

    // A changed reader stamp or ontology version is a stale graph.
    fs::remove_dir_all(&package).unwrap();
    store.pack(at, &package).unwrap();
    let mut graph = graph_json(&package);
    graph["reader"] = serde_json::json!("other-reader/9");
    let forged = forge(&package, at, &graph);
    let err = Store::verify_package(&package, &forged).err().unwrap();
    assert!(format!("{err:#}").contains("reader"), "{err:#}");

    fs::remove_dir_all(&package).unwrap();
    store.pack(at, &package).unwrap();
    let mut graph = graph_json(&package);
    graph["ontology"] = serde_json::json!("other-ontology");
    let forged = forge(&package, at, &graph);
    let err = Store::verify_package(&package, &forged).err().unwrap();
    assert!(format!("{err:#}").contains("ontology"), "{err:#}");
}

/// The same scripted reading through the plain reader port, as an ordinary
/// build or refresh of a graph root would use it.
struct Plain<'a>(&'a Scripted);

impl ceek_records::Reader for Plain<'_> {
    fn read(&self, doc: &Document) -> Result<Vec<Finding>, Refusal> {
        GraphReader::read(self.0, doc).map(|output| output.findings)
    }
}

#[test]
fn graph_rulings_survive_subset_and_refuse_graph_less_writes() {
    let temp = tempdir().unwrap();
    let recipe = recipe();
    let docs = docs(&recipe, temp.path());
    let store = Store::new(temp.path().join("store"));
    let reader = Scripted {
        calls: Cell::new(0),
    };
    let g = store
        .build_with_graph_reader(&recipe, docs.clone(), &reader, "scripted/1".into(), kinds())
        .unwrap();
    assert_eq!(g.identity().edges.len(), 3);

    // An ordinary build or forced refresh would seal no graph layer. Both are
    // refused before any reading, and CURRENT keeps the graph revision.
    let calls = reader.calls.get();
    for refused in [
        store.build_with_reader(&recipe, docs.clone(), &Plain(&reader), "scripted/1".into()),
        store.refresh_with_reader(&recipe, docs.clone(), &Plain(&reader), "scripted/1".into()),
    ] {
        let err = refused.err().expect("graph-less write refused").to_string();
        assert!(err.contains("holds graph readings at"), "{err}");
        assert!(err.contains(&g.reference().revision), "{err}");
    }
    assert_eq!(reader.calls.get(), calls, "refused before reading");
    assert_eq!(store.head().unwrap(), *g.reference());
    assert_eq!(store.current().unwrap().identity().edges.len(), 3);

    // A full subset carries every ruling, re-validated at its own pin.
    let all = Store::new(temp.path().join("all"))
        .subset(&g, "all".into(), docs.clone())
        .unwrap();
    assert_eq!(all.kinds(), g.kinds());
    assert_eq!(all.identity().at, *all.reference());
    assert_eq!(all.identity().edges.len(), 3);
    assert_eq!(all.identity().holders_of("claim-offa"), ["person:ada"]);
    assert_eq!(all.identity().speakers_of("disagree-1"), ["person:ada"]);
    assert_eq!(
        all.identity().disagreements.len(),
        g.identity().disagreements.len()
    );
    let rejects = all.identity().edges_from("rejects", "person:bo");
    assert_eq!(
        all.reopen_evidence(&rejects[0].evidence).unwrap(),
        "Bo rejects the reading."
    );

    // A subset keeps only the rulings of the documents it copies.
    let first: Vec<Document> = docs
        .iter()
        .filter(|d| d.id == "notes.md#0001")
        .cloned()
        .collect();
    let part = Store::new(temp.path().join("part"))
        .subset(&g, "part".into(), first)
        .unwrap();
    assert_eq!(part.identity().holders_of("claim-offa"), ["person:ada"]);
    assert!(part.identity().edges.is_empty());
    assert_eq!(part.kinds(), g.kinds());

    // Rulings whose subjects are declared in a dropped document cannot be
    // resolved, so the subset is refused and nothing is published.
    let third: Vec<Document> = docs
        .iter()
        .filter(|d| d.id == "notes.md#0003")
        .cloned()
        .collect();
    let orphan = Store::new(temp.path().join("orphan"));
    assert!(orphan.subset(&g, "orphan".into(), third).is_err());
    assert!(orphan.head().is_err(), "no revision was published");
}

#[test]
fn a_ruling_on_an_unread_document_is_refused() {
    let temp = tempdir().unwrap();
    let mut recipe = recipe();
    recipe.deferred.insert("deferred.md#0001".into());
    let docs = docs(&recipe, temp.path());
    let held = docs
        .iter()
        .find(|d| d.id == "deferred.md#0001")
        .unwrap()
        .clone();
    let reader = Scripted {
        calls: Cell::new(0),
    };
    let snapshot = Store::new(temp.path().join("store"))
        .build_with_graph_reader(&recipe, docs, &reader, "scripted/1".into(), kinds())
        .unwrap();
    let proposals = ProposedDecisions {
        entities: vec![entity("e-ada", "person:ada", "person", "Ada")],
        holders: vec![ProposedHolder {
            id: "h-deferred".into(),
            subject: "person:ada".into(),
            claim: "claim-deferred".into(),
            evidence: quote(&held, "A gold coin not yet read."),
            supersedes: None,
        }],
        ..Default::default()
    };
    let err = snapshot
        .admit_decisions(&proposals.bind(snapshot.reference()), &kinds())
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("decision h-deferred cites unread document deferred.md#0001"),
        "{err}"
    );
}
