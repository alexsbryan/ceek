use ceek_corpus::{Recipe, Store};
use ceek_records::{Finding, Proposal, Reader};
use corpus_protocol::{Document, Query, Read, Refusal, Status};
use std::{cell::Cell, path::Path};

fn inputs() -> (Recipe, Vec<Document>) {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/falkirk");
    let recipe = Recipe::load(&fixture.join("model.json")).unwrap();
    let docs = recipe.sources(&fixture.join("source")).unwrap();
    (recipe, docs)
}

#[test]
fn an_empty_field_is_explicit_and_a_bad_row_rejects_the_whole_document() {
    let (r, mut docs) = inputs();
    let mut doc = docs.pop().unwrap();
    doc.text = "Å🚋\n\nCost £32".into();
    let mut ontology = r.ontology;
    ontology.fields.retain(|k, _| k == "tram.cost");
    let proposal = |paragraph, value: &str| Proposal {
        subject: "town".into(),
        paragraph,
        verbatim: value.into(),
    };
    let admit = |rows| ontology.admit(&doc, [("tram.cost".into(), rows)].into());
    assert!(admit(vec![]).unwrap().is_empty());
    assert!(ontology.admit(&doc, Default::default()).is_err());
    assert!(
        ontology
            .admit(&doc, [("incorrect.field".into(), vec![])].into())
            .is_err()
    );
    let rows = admit(vec![proposal(2, "£32"), proposal(2, "£32")]).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].start, rows[0].end), (4, 12));
    for invalid in [
        proposal(0, "£32"),
        proposal(1, "£32"),
        proposal(3, "£32"),
        proposal(2, "£33"),
        proposal(2, ""),
    ] {
        assert!(admit(vec![proposal(2, "£32"), invalid]).is_err());
    }
}

#[test]
fn checkpoints_bind_reader_and_record_and_only_publish_complete_builds() {
    struct Probe {
        calls: Cell<usize>,
        fail_at: usize,
    }
    impl Reader for Probe {
        fn read(&self, doc: &Document) -> Result<Vec<Finding>, Refusal> {
            let call = self.calls.get() + 1;
            self.calls.set(call);
            if call == self.fail_at {
                return Err(Refusal::Invalid(doc.id.clone()));
            }
            Ok(vec![])
        }
    }

    let (mut r, mut docs) = inputs();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let probe = Probe {
        calls: Cell::new(0),
        fail_at: 7,
    };
    let build = |r: &Recipe, docs: &[Document], stamp: &str| {
        store.build_with_reader(r, docs.to_vec(), &probe, stamp.into())
    };
    assert!(store.build(&r, docs.clone()).is_err());
    assert!(build(&r, &docs, "").is_err());
    let mut mixed = r.clone();
    mixed.rules =
        serde_json::from_str::<Recipe>(include_str!("../../../fixtures/falkirk/recipe.json"))
            .unwrap()
            .rules;
    assert!(build(&mixed, &docs, "one").is_err());
    let first = build(&r, &docs, "one").unwrap();
    assert_eq!(
        build(&r, &docs, "one").unwrap().reference(),
        first.reference()
    );
    assert_eq!(probe.calls.get(), 5);
    assert!(build(&r, &docs, "two").is_err());
    assert_eq!(store.head().unwrap(), *first.reference());
    let second = build(&r, &docs, "two").unwrap();
    assert_ne!(first.reference(), second.reference());
    assert_eq!(probe.calls.get(), 11);
    docs[0].text.push('!');
    build(&r, &docs, "two").unwrap();
    assert_eq!(probe.calls.get(), 12);
    r.deferred.insert(docs[0].id.clone());
    let partial = build(&r, &docs, "two").unwrap();
    assert_eq!(
        partial.query(&Query::field("tram.cost")).unwrap().status,
        Status::NotSearched
    );
}
