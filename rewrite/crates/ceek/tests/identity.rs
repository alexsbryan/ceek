//! Explicit subject and relation rulings scoped to one pinned corpus revision:
//! homonyms stay apart, holders and speakers keep their roles, disputed links
//! reveal both sides, unknown kinds and stale pins refuse, and field-only links
//! never invent a quote.
use ceek_records::{
    AliasDecision, Decisions, Disagreement, EntityDecision, EvidenceLocator, FieldLocator,
    HolderDecision, Identity, Kinds, NameResolution, QuoteLocator, RelationDecision,
    SpeakerDecision, SupersededDecision, TypedEdge,
};
use corpus_protocol::{CorpusRef, Refusal};
use std::collections::BTreeSet;

fn pin(revision: &str) -> CorpusRef {
    CorpusRef {
        version: 1,
        corpus: "synthetic-identity".into(),
        revision: revision.into(),
    }
}

fn kinds() -> Kinds {
    Kinds {
        subjects: ["person".to_owned(), "organization".to_owned()]
            .into_iter()
            .collect(),
        relations: ["authored".to_owned(), "owns".to_owned()]
            .into_iter()
            .collect(),
        single_valued: ["owns".to_owned()].into_iter().collect(),
    }
}

fn entity(at: &CorpusRef, id: &str, subject: &str, kind: &str, name: &str) -> EntityDecision {
    EntityDecision {
        at: at.clone(),
        id: id.into(),
        subject: subject.into(),
        kind: kind.into(),
        name: name.into(),
        supersedes: None,
    }
}

fn alias(at: &CorpusRef, id: &str, subject: &str, name: &str) -> AliasDecision {
    AliasDecision {
        at: at.clone(),
        id: id.into(),
        subject: subject.into(),
        alias: name.into(),
        supersedes: None,
    }
}

fn quote(_at: &CorpusRef, document: &str, start: usize, end: usize, text: &str) -> EvidenceLocator {
    EvidenceLocator::Quote(QuoteLocator {
        document: document.into(),
        start,
        end,
        quote: text.into(),
    })
}

fn field(at: &CorpusRef, document: &str, key: &str, value: &str) -> EvidenceLocator {
    let _ = at;
    EvidenceLocator::Field(FieldLocator {
        document: document.into(),
        field: key.into(),
        value: value.into(),
    })
}

fn holder(
    at: &CorpusRef,
    id: &str,
    subject: &str,
    claim: &str,
    evidence: EvidenceLocator,
) -> HolderDecision {
    HolderDecision {
        at: at.clone(),
        id: id.into(),
        subject: subject.into(),
        claim: claim.into(),
        evidence,
        supersedes: None,
    }
}

fn speaker(
    at: &CorpusRef,
    id: &str,
    subject: &str,
    statement: &str,
    evidence: EvidenceLocator,
) -> SpeakerDecision {
    SpeakerDecision {
        at: at.clone(),
        id: id.into(),
        subject: subject.into(),
        statement: statement.into(),
        evidence,
        supersedes: None,
    }
}

fn relation(
    at: &CorpusRef,
    id: &str,
    kind: &str,
    from: &str,
    to: &str,
    evidence: EvidenceLocator,
) -> RelationDecision {
    RelationDecision {
        at: at.clone(),
        id: id.into(),
        edge: TypedEdge {
            kind: kind.into(),
            from: from.into(),
            to: to.into(),
        },
        evidence,
        supersedes: None,
    }
}

#[test]
fn homonyms_stay_distinct_and_only_an_explicit_alias_disambiguates() {
    let at = pin("rev-1");
    let mut decisions = Decisions {
        entities: vec![
            entity(&at, "e-jqa", "person:jqa", "person", "John Anderson"),
            entity(&at, "e-jand", "person:jand", "person", "John Anderson"),
        ],
        ..Default::default()
    };
    let resolved = Identity::resolve(&at, &decisions, &kinds()).unwrap();
    assert_eq!(resolved.subjects.len(), 2);
    assert_eq!(
        resolved.resolve_name("John Anderson"),
        NameResolution::Ambiguous(vec!["person:jand".into(), "person:jqa".into()])
    );
    assert_eq!(resolved.resolve_name("Nobody"), NameResolution::Unknown);

    // An explicit alias names one of the two homonyms; it never merges them.
    decisions
        .aliases
        .push(alias(&at, "a-jqa", "person:jqa", "JQA"));
    let resolved = Identity::resolve(&at, &decisions, &kinds()).unwrap();
    assert_eq!(
        resolved.resolve_name("JQA"),
        NameResolution::Unique("person:jqa".into())
    );
    assert_eq!(
        resolved.resolve_name("John Anderson"),
        NameResolution::Ambiguous(vec!["person:jand".into(), "person:jqa".into()])
    );
    assert_eq!(resolved.aliases.len(), 1);
    assert!(resolved.aliases[0].alias == "JQA");
    assert!(resolved.subjects.contains_key("person:jand"));
    assert!(resolved.subjects.contains_key("person:jqa"));
}

#[test]
fn two_speakers_with_one_name_stay_distinct_under_a_pinned_ruling() {
    let at = pin("rev-1");
    let decisions = Decisions {
        entities: vec![
            entity(&at, "e-1", "person:one", "person", "John Anderson"),
            entity(&at, "e-2", "person:two", "person", "John Anderson"),
        ],
        aliases: vec![alias(&at, "a-1", "person:one", "JQA")],
        holders: vec![holder(
            &at,
            "h-1",
            "person:one",
            "claim-1",
            quote(&at, "sep.md", 0, 8, "Searle x"),
        )],
        speakers: vec![
            speaker(
                &at,
                "s-1",
                "person:one",
                "msg-1",
                quote(&at, "mail/one.md", 0, 7, "From A:"),
            ),
            speaker(
                &at,
                "s-2",
                "person:two",
                "msg-2",
                quote(&at, "mail/two.md", 0, 7, "From B:"),
            ),
        ],
        ..Default::default()
    };
    let resolved = Identity::resolve(&at, &decisions, &kinds()).unwrap();
    assert_eq!(resolved.speakers.len(), 2);
    assert_eq!(resolved.speakers_of("msg-1"), ["person:one"]);
    assert_eq!(resolved.speakers_of("msg-2"), ["person:two"]);
    // The alias ruling did not conflate the speakers, and a speaker is not a
    // holder.
    assert_eq!(resolved.holders_of("claim-1"), ["person:one"]);
    assert!(resolved.holders_of("msg-1").is_empty());
    assert!(resolved.speakers_of("claim-1").is_empty());
    assert!(resolved.disagreements.is_empty());
    assert!(resolved.check_pin(&at).is_ok());
}

#[test]
fn disputed_links_keep_both_sides_as_a_separate_disagreement() {
    let at = pin("rev-1");
    let decisions = Decisions {
        entities: vec![
            entity(&at, "e-a", "person:a", "person", "Ada"),
            entity(&at, "e-b", "person:b", "person", "Bo"),
            entity(&at, "e-c", "person:c", "person", "Cy"),
        ],
        relations: vec![
            relation(
                &at,
                "r-1",
                "owns",
                "person:a",
                "person:b",
                field(&at, "deed.md", "owner", "Bo"),
            ),
            relation(
                &at,
                "r-2",
                "owns",
                "person:a",
                "person:c",
                field(&at, "ledger.md", "owner", "Cy"),
            ),
        ],
        aliases: vec![
            alias(&at, "a-1", "person:a", "A"),
            alias(&at, "a-2", "person:b", "A"),
        ],
        ..Default::default()
    };
    let resolved = Identity::resolve(&at, &decisions, &kinds()).unwrap();
    assert_eq!(resolved.edges.len(), 2);
    assert_eq!(
        resolved
            .edges
            .iter()
            .map(|r| r.edge.to.as_str())
            .collect::<Vec<_>>(),
        ["person:b", "person:c"]
    );
    assert_eq!(resolved.aliases.len(), 2);
    assert_eq!(
        resolved.resolve_name("A"),
        NameResolution::Ambiguous(vec!["person:a".into(), "person:b".into()])
    );
    assert_eq!(resolved.disagreements.len(), 2);
    let about: BTreeSet<_> = resolved
        .disagreements
        .iter()
        .map(|d| d.about.as_str())
        .collect();
    assert_eq!(about, BTreeSet::from(["alias:A", "edge:owns:person:a"]));
    let edge_dispute: &Disagreement = resolved
        .disagreements
        .iter()
        .find(|d| d.about == "edge:owns:person:a")
        .unwrap();
    assert_eq!(edge_dispute.decisions, ["r-1", "r-2"]);
    assert_eq!(edge_dispute.subjects, ["person:b", "person:c"]);
}

#[test]
fn unknown_kinds_and_unbound_subjects_are_refused_by_name() {
    let at = pin("rev-1");
    let decisions = Decisions {
        entities: vec![entity(&at, "e-1", "person:a", "spirit", "Ada")],
        ..Default::default()
    };
    assert!(matches!(
        Identity::resolve(&at, &decisions, &kinds()),
        Err(Refusal::Unknown(kind)) if kind == "spirit"
    ));

    let decisions = Decisions {
        entities: vec![entity(&at, "e-1", "person:a", "person", "Ada")],
        relations: vec![relation(
            &at,
            "r-1",
            "mentions",
            "person:a",
            "person:a",
            field(&at, "doc.md", "mentions", "Ada"),
        )],
        ..Default::default()
    };
    assert!(matches!(
        Identity::resolve(&at, &decisions, &kinds()),
        Err(Refusal::Unknown(kind)) if kind == "mentions"
    ));

    let decisions = Decisions {
        entities: vec![entity(&at, "e-1", "person:a", "person", "Ada")],
        relations: vec![relation(
            &at,
            "r-1",
            "owns",
            "person:a",
            "person:missing",
            field(&at, "doc.md", "owner", "Nobody"),
        )],
        ..Default::default()
    };
    assert!(matches!(
        Identity::resolve(&at, &decisions, &kinds()),
        Err(Refusal::Invalid(_))
    ));
}

#[test]
fn stale_pins_refuse_decisions_and_resolved_sets() {
    let old = pin("rev-old");
    let new = pin("rev-new");
    let decisions = Decisions {
        entities: vec![entity(&old, "e-1", "person:a", "person", "Ada")],
        relations: vec![relation(
            &old,
            "r-1",
            "owns",
            "person:a",
            "person:a",
            field(&old, "doc.md", "owner", "Ada"),
        )],
        ..Default::default()
    };
    let resolved = Identity::resolve(&old, &decisions, &kinds()).unwrap();
    assert!(resolved.check_pin(&old).is_ok());
    assert!(matches!(resolved.check_pin(&new), Err(Refusal::Invalid(_))));

    // One stale decision in an otherwise current set is refused whole.
    let mut mixed = decisions.clone();
    mixed.relations[0].at = new.clone();
    assert!(matches!(
        Identity::resolve(&old, &mixed, &kinds()),
        Err(Refusal::Invalid(_))
    ));

    // A deserialized resolved set cannot carry a decision from another pin.
    let mut tampered = resolved.clone();
    tampered.edges[0].at = new.clone();
    assert!(matches!(tampered.check_pin(&old), Err(Refusal::Invalid(_))));
}

#[test]
fn cycles_and_bad_supersession_chains_are_refused() {
    let at = pin("rev-1");
    let decisions = Decisions {
        entities: vec![
            entity(&at, "e-a", "a", "person", "Ada"),
            entity(&at, "e-b", "b", "person", "Bo"),
        ],
        aliases: vec![alias(&at, "a-1", "a", "b"), alias(&at, "a-2", "b", "a")],
        ..Default::default()
    };
    assert!(matches!(
        Identity::resolve(&at, &decisions, &kinds()),
        Err(Refusal::Invalid(_))
    ));

    let decisions = Decisions {
        entities: vec![
            entity(&at, "e-a", "person:a", "person", "Ada"),
            entity(&at, "e-b", "person:b", "person", "Bo"),
        ],
        aliases: vec![
            AliasDecision {
                supersedes: Some("a-3".into()),
                ..alias(&at, "a-2", "person:b", "A")
            },
            AliasDecision {
                supersedes: Some("a-2".into()),
                ..alias(&at, "a-3", "person:b", "A")
            },
        ],
        ..Default::default()
    };
    assert!(matches!(
        Identity::resolve(&at, &decisions, &kinds()),
        Err(Refusal::Invalid(_))
    ));

    let decisions = Decisions {
        entities: vec![entity(&at, "e-1", "person:a", "person", "Ada")],
        aliases: vec![AliasDecision {
            supersedes: Some("a-1".into()),
            ..alias(&at, "a-1", "person:a", "A")
        }],
        ..Default::default()
    };
    assert!(matches!(
        Identity::resolve(&at, &decisions, &kinds()),
        Err(Refusal::Invalid(_))
    ));

    // A single-step alias without a chain is the positive control.
    let ok = Decisions {
        entities: vec![entity(&at, "e-1", "person:a", "person", "Ada")],
        aliases: vec![alias(&at, "a-1", "person:a", "A")],
        ..Default::default()
    };
    assert_eq!(
        Identity::resolve(&at, &ok, &kinds())
            .unwrap()
            .resolve_name("A"),
        NameResolution::Unique("person:a".into())
    );
}

#[test]
fn superseded_decisions_are_retained_apart_from_standing_ones() {
    let at = pin("rev-1");
    let decisions = Decisions {
        entities: vec![entity(&at, "e-1", "person:a", "person", "Ada")],
        aliases: vec![
            alias(&at, "a-old", "person:a", "A"),
            AliasDecision {
                supersedes: Some("a-old".into()),
                ..alias(&at, "a-new", "person:a", "Ada L")
            },
        ],
        ..Default::default()
    };
    let resolved = Identity::resolve(&at, &decisions, &kinds()).unwrap();
    assert_eq!(resolved.aliases.len(), 1);
    assert_eq!(resolved.aliases[0].id, "a-new");
    assert_eq!(
        resolved.resolve_name("Ada L"),
        NameResolution::Unique("person:a".into())
    );
    assert_eq!(resolved.resolve_name("A"), NameResolution::Unknown);
    assert_eq!(resolved.superseded.len(), 1);
    let retired: &SupersededDecision = &resolved.superseded[0];
    assert_eq!(retired.id, "a-old");
    assert_eq!(retired.by, "a-new");
    assert!(matches!(
        &retired.decision,
        ceek_records::Decision::Alias(old) if old.id == "a-old" && old.alias == "A"
    ));
}

#[test]
fn field_only_links_never_manufacture_a_quote() {
    let at = pin("rev-1");
    let decisions = Decisions {
        entities: vec![
            entity(&at, "e-1", "person:a", "person", "Ada"),
            entity(&at, "e-2", "org:x", "organization", "Example"),
        ],
        relations: vec![
            relation(
                &at,
                "r-field",
                "owns",
                "person:a",
                "org:x",
                field(&at, "deed.md", "owner", "Ada"),
            ),
            relation(
                &at,
                "r-quote",
                "authored",
                "person:a",
                "org:x",
                quote(&at, "note.md", 2, 6, "note"),
            ),
        ],
        ..Default::default()
    };
    let resolved = Identity::resolve(&at, &decisions, &kinds()).unwrap();
    let field_edge = resolved.edges.iter().find(|r| r.id == "r-field").unwrap();
    assert_eq!(field_edge.evidence.quote(), None);
    assert_eq!(field_edge.quote(), None);
    let json = serde_json::to_value(field_edge).unwrap();
    assert_eq!(json["evidence"]["field"]["field"], "owner");
    assert!(json["evidence"]["field"].get("quote").is_none());
    assert!(json["evidence"]["field"].get("start").is_none());
    assert!(json["evidence"]["field"].get("end").is_none());
    let quote_edge = resolved.edges.iter().find(|r| r.id == "r-quote").unwrap();
    assert_eq!(quote_edge.evidence.quote(), Some("note"));
    assert_eq!(quote_edge.quote(), Some("note"));
    assert_eq!(quote_edge.evidence.document(), "note.md");

    // A field locator with an empty field or value is refused, never filled in.
    let bad = Decisions {
        entities: vec![
            entity(&at, "e-1", "person:a", "person", "Ada"),
            entity(&at, "e-2", "org:x", "organization", "Example"),
        ],
        relations: vec![relation(
            &at,
            "r-bad",
            "owns",
            "person:a",
            "org:x",
            EvidenceLocator::Field(FieldLocator {
                document: "deed.md".into(),
                field: "".into(),
                value: "Ada".into(),
            }),
        )],
        ..Default::default()
    };
    assert!(Identity::resolve(&at, &bad, &kinds()).is_err());
}

#[test]
fn replay_is_stable_across_order_json_and_repeated_runs() {
    let at = pin("rev-1");
    let decisions = Decisions {
        entities: vec![
            entity(&at, "e-b", "person:b", "person", "Bo"),
            entity(&at, "e-a", "person:a", "person", "Ada"),
        ],
        aliases: vec![
            alias(&at, "a-2", "person:b", "B"),
            alias(&at, "a-1", "person:a", "A"),
        ],
        holders: vec![
            holder(
                &at,
                "h-2",
                "person:b",
                "claim-2",
                quote(&at, "d2.md", 0, 2, "Bo"),
            ),
            holder(
                &at,
                "h-1",
                "person:a",
                "claim-1",
                field(&at, "d1.md", "holder", "Ada"),
            ),
        ],
        speakers: vec![
            speaker(
                &at,
                "s-2",
                "person:b",
                "msg-2",
                quote(&at, "m2.md", 0, 2, "Bo"),
            ),
            speaker(
                &at,
                "s-1",
                "person:a",
                "msg-1",
                quote(&at, "m1.md", 0, 3, "Ada"),
            ),
        ],
        relations: vec![
            relation(
                &at,
                "r-2",
                "authored",
                "person:b",
                "person:a",
                field(&at, "m2.md", "from", "Bo"),
            ),
            relation(
                &at,
                "r-1",
                "authored",
                "person:a",
                "person:b",
                quote(&at, "m1.md", 0, 3, "Ada"),
            ),
        ],
    };
    let forward = Identity::resolve(&at, &decisions, &kinds()).unwrap();
    let again = Identity::resolve(&at, &decisions, &kinds()).unwrap();
    assert_eq!(forward, again);

    let mut reversed = decisions.clone();
    reversed.entities.reverse();
    reversed.aliases.reverse();
    reversed.holders.reverse();
    reversed.speakers.reverse();
    reversed.relations.reverse();
    let backward = Identity::resolve(&at, &reversed, &kinds()).unwrap();
    assert_eq!(forward, backward);

    let json = serde_json::to_string(&forward).unwrap();
    let restored: Identity = serde_json::from_str(&json).unwrap();
    assert_eq!(restored, forward);
    assert!(restored.check_pin(&at).is_ok());

    let decisions_json = serde_json::to_string(&decisions).unwrap();
    let restored_decisions: Decisions = serde_json::from_str(&decisions_json).unwrap();
    assert_eq!(
        Identity::resolve(&at, &restored_decisions, &kinds()).unwrap(),
        forward
    );

    // Every collection is ordered deterministically, not by input order.
    assert_eq!(
        forward
            .aliases
            .iter()
            .map(|a| a.id.as_str())
            .collect::<Vec<_>>(),
        ["a-1", "a-2"]
    );
    assert_eq!(
        forward
            .edges
            .iter()
            .map(|r| r.id.as_str())
            .collect::<Vec<_>>(),
        ["r-1", "r-2"]
    );
}
