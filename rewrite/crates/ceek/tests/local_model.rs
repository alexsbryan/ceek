//! Black-box proof. Only the build subprocess is given a model address.
use ceek_corpus::{Snapshot, Store};
use ceek_research::Verdict;
use corpus_protocol::{Query, Read, SemanticSupport, Status};
use std::{env, fs, path::Path, process::Command};

fn read_all(s: &Snapshot, model: &str, field: &str) -> Vec<(String, String)> {
    let answer = s.query(&Query::field(field)).unwrap();
    assert_eq!(answer.status, Status::Stated);
    assert_eq!(answer.coverage.examined.len(), s.documents().len());
    assert!(answer.coverage.missing.is_empty());
    assert!(
        answer
            .coverage
            .reader
            .as_ref()
            .unwrap()
            .starts_with(&format!("{model}@"))
    );
    let mut facts = Vec::new();
    for row in answer.rows {
        let p = s.reopen(&row.cite).unwrap();
        assert!(p.quote.contains(&row.fact.value));
        assert_eq!(p.model_reader, answer.coverage.reader);
        assert_eq!(
            ceek_evidence::support(&p, &row.fact),
            SemanticSupport::Unknown
        );
        facts.push((row.cite.document, row.fact.value));
    }
    facts.sort();
    facts
}

#[test]
#[ignore = "requires an explicitly named local model and loopback port"]
fn raw_documents_to_offline_evidence() -> anyhow::Result<()> {
    let model = env::var("CEEK_READER_MODEL")?;
    let port = env::var("CEEK_LOCAL_READER_PORT")?;
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let build = |name: &str| -> anyhow::Result<Store> {
        let root = dir.join(name);
        let path = fixtures.join(name);
        let status = Command::new(env!("CARGO_BIN_EXE_ceek"))
            .env_clear()
            .arg("--root")
            .arg(&root)
            .arg("build")
            .arg(path.join("model.json"))
            .arg(path.join("source"))
            .args(["--reader-model", &model, "--local-reader-port", &port])
            .status()?;
        assert!(status.success());
        let store = Store::new(root);
        assert!(store.current()?.recipe().rules.is_empty());
        Ok(store)
    };

    let a = build("falkirk")?;
    a.rebuild(&a.head()?)?;
    let s = a.current()?;
    assert_eq!(s.documents().len(), 5);
    for (field, source, value) in [
        ("contract", "act-and-construction.md", "£214,000"),
        ("cost", "act-and-construction.md", "£223,400"),
        ("engineer", "cable-haulage-section.md", "Amelia Voss"),
        ("incline", "cable-haulage-section.md", "1,260"),
        ("passengers", "early-ridership.md", "2,314,807"),
        ("electric", "electrification-1906.md", "£88,500"),
        ("conversion", "electrification-1906.md", "1 April 1907"),
    ] {
        assert_eq!(
            read_all(&s, &model, &format!("tram.{field}")),
            [(source.into(), value.into())],
            "{field}"
        );
    }
    let first = dir.join("first");
    let plan = |file: &str| serde_json::from_slice(&fs::read(fixtures.join(file)).unwrap());
    ceek::start(&s, &first, plan("falkirk/first.json")?, true)?;
    assert_eq!(ceek::resume(&a, &first, None)?.spent(), (5, 5));
    let saved = Store::new(dir.join("saved"));
    ceek::reuse(&a, &first, &saved)?;
    fs::rename(dir.join("falkirk"), dir.join("unavailable"))?;
    let run = ceek::start(
        &saved.current()?,
        &dir.join("second"),
        plan("falkirk/second.json")?,
        false,
    )?;
    assert_eq!(
        run.claims
            .iter()
            .map(|c| c.row.fact.value.as_str())
            .collect::<Vec<_>>(),
        ["£223,400", "£88,500", "Amelia Voss", "2,314,807"]
    );
    assert!(
        run.claims
            .iter()
            .all(|c| c.verdict == Verdict::CouldNotJudge)
    );

    let w = build("wessex")?;
    let pack = dir.join("pack");
    let at = w.head()?;
    w.pack(&at, &pack)?;
    fs::rename(dir.join("wessex"), dir.join("unavailable-w"))?;
    let installed = Store::new(dir.join("installed")).install(&pack, &at)?;
    assert_eq!(installed.documents().len(), 20);
    for (field, expected) in [
        (
            "coin.material",
            [
                (1, "silver"),
                (2, "silver"),
                (3, "silver"),
                (4, "gold"),
                (5, "gold"),
                (6, "silver"),
                (7, "billon"),
            ],
        ),
        (
            "attribution.scholar",
            [
                (15, "Halstead"),
                (16, "Ferreira"),
                (17, "Nkemdirim"),
                (18, "Vasquez"),
                (19, "Ferreira"),
                (20, "Halstead"),
                (20, "Nkemdirim"),
            ],
        ),
    ] {
        assert_eq!(
            read_all(&installed, &model, field),
            expected.map(|(i, v)| (format!("wessex-hoard.md#{i:04}"), v.into()))
        );
    }
    let ask = |field: &str, value: &str| {
        installed.query(&Query {
            value: Some(value.into()),
            ..Query::field(field)
        })
    };
    let gold = ask("coin.material", "gold")?;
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
    let absent = ask("attribution.scholar", "Efe")?;
    assert_eq!(absent.status, Status::SearchedNotFound);
    assert_eq!(absent.coverage.examined.len(), 20);
    Ok(())
}
