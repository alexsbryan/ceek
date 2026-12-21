use ceek_corpus::{Recipe, Snapshot, Store};
use ceek_research::{Plan, Verdict};
use corpus_protocol::{CitationCheck, Query, Read, SemanticSupport, Status};
use std::path::PathBuf;
use tempfile::tempdir;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}
fn build(s: &Store, name: &str) -> Snapshot {
    let path = fixture(name);
    let recipe = Recipe::load(&path.join("recipe.json")).unwrap();
    let docs = recipe.sources(&path.join("source")).unwrap();
    s.build(&recipe, docs).unwrap()
}
fn ask(s: &Snapshot, field: &str, value: Option<&str>) -> corpus_protocol::Answer {
    let mut q = Query::field(field);
    q.value = value.map(str::to_string);
    s.query(&q).unwrap()
}
#[test]
fn falkirk() {
    let temp = tempdir().unwrap();
    let store = Store::new(temp.path());
    let s = build(&store, "falkirk");
    assert_eq!(s.documents().len(), 5);
    let mut pinned = vec![];
    for (field, value) in [
        ("contract", "£214,000"),
        ("cost", "£223,400"),
        ("passengers", "2,314,807"),
        ("engineer", "Amelia Voss"),
        ("electric", "£88,500"),
    ] {
        let a = ask(&s, &format!("tram.{field}"), None);
        assert_eq!(a.rows.len(), 1, "{field}");
        let row = &a.rows[0];
        assert_eq!(row.fact.value, value);
        let p = s.reopen(&row.cite).unwrap();
        assert!(p.quote.contains(value));
        pinned.push((row.clone(), p));
    }
    let row = &pinned[1].0;
    let mut bad = row.fact.clone();
    bad.value = "£223,401".into();
    let v = ceek_evidence::check(&s, &bad, &row.cite, true);
    assert_eq!(v.citation, CitationCheck::Reopened);
    assert_eq!(v.support, SemanticSupport::Contradicted);
    assert_eq!(
        ceek_evidence::check(&s, &bad, &row.cite, false).support,
        SemanticSupport::Unassessed
    );
    let mut forged = row.cite.clone();
    forged.document = "missing".into();
    assert!(s.reopen(&forged).is_err());
    store.rebuild(s.reference()).unwrap();
    let reopened = store.current().unwrap();
    for (row, p) in pinned {
        assert_eq!(reopened.reopen(&row.cite).unwrap(), p);
    }
}
#[test]
fn reuse() {
    let temp = tempdir().unwrap();
    let store = Store::new(temp.path().join("original"));
    let s = build(&store, "falkirk");
    let run = temp.path().join("run");
    let plan: Plan =
        serde_json::from_str(include_str!("../../../fixtures/falkirk/first.json")).unwrap();
    let first = ceek::start(&s, &run, plan.clone(), true).unwrap();
    assert_eq!(first.rounds.len(), 1);
    let mut changed = plan.clone();
    changed.searches += 1;
    assert!(ceek::resume(&store, &run, Some(&changed)).is_err());
    let result = ceek::resume(&store, &run, None).unwrap();
    assert_eq!(result.rounds[0], first.rounds[0]);
    assert_eq!(result.rounds[1].number, 2);
    let dest = Store::new(temp.path().join("saved"));
    let saved = ceek::reuse(&store, &run, &dest).unwrap();
    std::fs::rename(temp.path().join("original"), temp.path().join("offline")).unwrap();
    let b: Plan =
        serde_json::from_str(include_str!("../../../fixtures/falkirk/second.json")).unwrap();
    assert_eq!(result.spent(), (5, 5));
    assert_eq!(saved.documents().len(), 4);
    assert!(
        !result
            .claims
            .iter()
            .any(|c| c.row.fact.field == "tram.engineer" || c.row.fact.field == "tram.electric")
    );
    let report = ceek::start(&saved, &temp.path().join("second"), b, false).unwrap();
    assert_eq!(report.claims.len(), 4);
    for c in report.claims {
        assert_eq!(c.verdict, Verdict::CouldNotJudge);
        assert!(saved.reopen(&c.row.cite).is_ok());
    }
}
#[test]
fn reader() {
    let temp = tempdir().unwrap();
    let store = Store::new(temp.path().join("build"));
    let s = build(&store, "wessex");
    let pack = temp.path().join("package");
    store.pack(s.reference(), &pack).unwrap();
    let other = Store::new(temp.path().join("install"));
    let offline = other.install(&pack, s.reference()).unwrap();
    let gold = ask(&offline, "coin.material", Some("gold"));
    assert_eq!(
        gold.rows
            .iter()
            .map(|r| r.fact.subject.as_str())
            .collect::<Vec<_>>(),
        [
            "Coenwulf gold mancus, Wessex Down 5",
            "Offa gold imitation dinar, Wessex Down 4"
        ]
    );
    for r in gold.rows {
        assert!(offline.reopen(&r.cite).unwrap().quote.contains("gold"));
    }
    let absent = ask(&offline, "attribution.scholar", Some("Efe"));
    assert_eq!(absent.status, Status::SearchedNotFound);
    assert_eq!(absent.coverage.examined.len(), 20);
    assert!(
        !ask(&offline, "attribution.scholar", Some("Halstead"))
            .rows
            .is_empty()
    );
    assert!(offline.query(&Query::field("unknown")).is_err());
}
#[test]
fn revision() {
    let temp = tempdir().unwrap();
    let store = Store::new(temp.path());
    let a = build(&store, "falkirk");
    let kept = ceek::keep(&a, &Query::field("tram.cost")).unwrap();
    let pin = &kept.answer.rows[0].cite;
    for metadata in [false, true] {
        let mut docs = a.documents().to_vec();
        let doc = docs.iter_mut().find(|d| d.id == pin.document).unwrap();
        if metadata {
            doc.metadata.insert("edition".into(), "B".into());
        } else {
            doc.text = doc.text.replace("£223,400", "£224,400");
        }
        let b = store.build(a.recipe(), docs).unwrap();
        assert!(b.reopen(pin).is_err());
        let delta = ceek::compare(&store, &kept).unwrap();
        assert!(delta.flagged);
        assert_eq!(delta.answer_changed, !metadata);
        assert_eq!(
            store.open(&pin.at).unwrap().reopen(pin).unwrap(),
            a.reopen(pin).unwrap()
        );
        store.build(a.recipe(), a.documents().to_vec()).unwrap();
        assert!(!ceek::compare(&store, &kept).unwrap().flagged);
    }
}

#[test]
fn coverage_fails_closed_and_rulings_survive_rebuild() {
    let dir = tempdir().unwrap();
    let store = Store::new(dir.path());
    let s = build(&store, "falkirk");
    let mut recipe = s.recipe().clone();
    let mut docs = s.documents().to_vec();
    let cost = Query::field("tram.cost");
    let pin = s.query(&cost).unwrap().rows[0].cite.clone();
    recipe.deferred.insert(pin.document.clone());
    let partial = store.build(&recipe, docs.clone()).unwrap();
    let a = partial.query(&cost).unwrap();
    assert_eq!(a.status, Status::NotSearched);
    assert_eq!(a.coverage.missing, std::slice::from_ref(&pin.document));
    assert_eq!(a.coverage.examined.len(), 4);
    recipe.rules.clear();
    recipe.deferred.clear();
    let none = store.build(&recipe, docs.clone()).unwrap();
    assert_eq!(none.query(&cost).unwrap().status, Status::NotSearched);
    assert!(none.query(&cost).unwrap().coverage.reader.is_none());

    let mut recipe = s.recipe().clone();
    recipe
        .ontology
        .aliases
        .insert("Port Falkirk".into(), "Tramway".into());
    let mut doc = docs[0].clone();
    doc.id = "appeal".into();
    doc.origin = "town ledgers".into();
    doc.text =
        "Open dispute. The final construction cost to the council was therefore £250,010.".into();
    docs.push(doc);
    let next = store.build(&recipe, docs).unwrap();
    assert!(next.reopen(&pin).is_err());
    store.rebuild(next.reference()).unwrap();
    let mut q = cost;
    q.subject = Some("Port Falkirk".into());
    q.value = Some("£223,400".into());
    let a = store.current().unwrap().query(&q).unwrap();
    assert_eq!(a.status, Status::Disputed);
    assert_eq!(a.rows.len(), 2);
    assert!(a.rows.iter().all(|r| r.fact.subject == "Tramway"));
    assert_eq!(a.rows[1].fact.value, "£250,010");
}

#[test]
fn corroboration_requires_independent_originals_and_budget() {
    let dir = tempdir().unwrap();
    let store = Store::new(dir.path());
    let a = build(&store, "falkirk");
    let plan = Plan {
        question: "Final cost?".into(),
        targets: vec![Query::field("tram.cost")],
        searches: 1,
        fetches: 3,
        rounds: 2,
    };
    let test = |s: &Snapshot, name: &str, p: &Plan| {
        ceek::start(s, &dir.path().join(name), p.clone(), false).unwrap()
    };
    let mut docs = a.documents().to_vec();
    let mut copy = docs[0].clone();
    copy.id = "copy".into();
    copy.origin = "another path".into();
    docs.push(copy);
    let b = store.build(a.recipe(), docs.clone()).unwrap();
    let duplicated = test(&b, "duplicate", &plan);
    assert_eq!(duplicated.claims[0].verdict, Verdict::CouldNotJudge);
    docs[5].origin = docs[0].origin.clone();
    docs[5].text="A later edition records that the final construction cost to the council was therefore £223,400.".into();
    let c = store.build(a.recipe(), docs.clone()).unwrap();
    assert_eq!(
        test(&c, "same-origin", &plan).claims[0].verdict,
        Verdict::CouldNotJudge
    );
    docs[5].origin = "independent town audit".into();
    let d = store.build(a.recipe(), docs).unwrap();
    let confirmed = test(&d, "positive", &plan);
    assert_eq!(confirmed.claims[0].verdict, Verdict::Passed);
    assert_eq!(confirmed.claims[0].witnesses.len(), 2);
    let mut limited = plan;
    limited.fetches = 1;
    let cut = test(&d, "cut", &limited);
    assert_eq!(cut.spent(), (1, 1));
    assert!(cut.gaps[0].contains("budget exhausted"));
    assert_eq!(cut.claims[0].verdict, Verdict::CouldNotJudge);
    limited.searches = 0;
    let empty = test(&d, "unsearched", &limited);
    assert_eq!(empty.spent(), (0, 0));
    assert!(empty.claims.is_empty());
    assert!(empty.gaps[0].contains("search budget"));
}

#[test]
fn damaged_layers_or_wrong_pins_refuse_before_publication() {
    use std::fs;
    let dir = tempdir().unwrap();
    let store = Store::new(dir.path());
    let s = build(&store, "falkirk");
    let at = s.reference();
    let mut pin = s.query(&Query::field("tram.engineer")).unwrap().rows[0]
        .cite
        .clone();
    pin.end += 1;
    assert!(s.reopen(&pin).is_err());
    let cache = dir.path().join(format!("{}.index.json", at.revision));
    fs::write(&cache, b"{}").unwrap();
    assert!(store.current().is_err());
    store.rebuild(at).unwrap();
    let pack = dir.path().join("pack");
    store.pack(at, &pack).unwrap();
    let dest = Store::new(dir.path().join("dest"));
    let mut bad = at.clone();
    bad.version = 2;
    assert!(dest.install(&pack, &bad).is_err());
    bad = at.clone();
    bad.corpus = "different".into();
    assert!(dest.install(&pack, &bad).is_err());
    fs::write(pack.join("documents.parquet"), b"wrong").unwrap();
    assert!(dest.install(&pack, at).is_err());
    assert!(dest.head().is_err());
    let path = dir.path().join(&at.revision).join("reading.json");
    let mut data: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    data[0]["record"] = "stale".into();
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    assert!(store.current().is_err());
    assert!(store.rebuild(at).is_err());
}

#[test]
fn a_new_document_is_extracted_and_a_changed_graph_rejects_old_tokens() {
    let dir = tempdir().unwrap();
    let store = Store::new(dir.path());
    let a = build(&store, "wessex");
    let mut docs = a.documents().to_vec();
    let mut new = docs[0].clone();
    new.id = "new".into();
    new.origin = "new catalogue".into();
    new.text="# Catalogue entry 81 — A recent find\n\nA gold penny of Edith, in very good condition. Catalogue reference Wessex Down 81.".into();
    docs.push(new);
    let b = store.build(a.recipe(), docs.clone()).unwrap();
    let gold = ask(&b, "coin.material", Some("gold"));
    assert_eq!(gold.rows.len(), 3);
    let row = gold
        .rows
        .iter()
        .find(|r| r.fact.subject == "Edith gold penny, Wessex Down 81")
        .unwrap();
    assert!(b.reopen(&row.cite).unwrap().quote.contains("Edith"));
    let mut changed = b.recipe().clone();
    changed
        .ontology
        .aliases
        .insert(row.fact.subject.clone(), "Alternate label".into());
    let c = store.build(&changed, docs).unwrap();
    assert!(c.reopen(&row.cite).is_err());
    let confirmed = store.open(&row.cite.at).unwrap();
    assert_eq!(
        confirmed.reopen(&row.cite).unwrap(),
        b.reopen(&row.cite).unwrap()
    );
}

#[test]
fn under_a_tight_budget_an_unanswered_field_precedes_a_duplicate() {
    let dir = tempdir().unwrap();
    let store = Store::new(dir.path());
    let a = build(&store, "falkirk");
    let mut docs = a.documents().to_vec();
    let mut second = docs[0].clone();
    second.id = "copy".into();
    docs.push(second);
    let b = store.build(a.recipe(), docs).unwrap();
    let plan = Plan {
        question: "Cost and engineer?".into(),
        targets: vec![Query::field("tram.cost"), Query::field("tram.engineer")],
        searches: 2,
        fetches: 2,
        rounds: 3,
    };
    let report = ceek::start(&b, &dir.path().join("budget"), plan, false).unwrap();
    assert_eq!(report.spent(), (2, 2));
    assert_eq!(report.claims.len(), 2);
    assert_eq!(report.claims[1].row.fact.value, "Amelia Voss");
}
