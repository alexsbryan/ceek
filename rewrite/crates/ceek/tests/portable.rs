//! Portable packages bind licence, grant, record numbering, readings and an
//! optional embedding space into the package reference. Export refuses an
//! unauthorized release, staged contents are validated before promotion,
//! and an installed package restores word and vector lookup without
//! inference while a local v1 package keeps its original shape.
use ceek_corpus::portable::{ExportOptions, Grant};
use ceek_corpus::retrieval::{
    EmbeddingStamp, Embeddings, Normalization, PassageEmbedding, RetrievalState, SearchRequest,
    VectorQuery,
};
use ceek_corpus::{Recipe, Snapshot, Store};
use corpus_protocol::{CorpusRef, Custody, Document, Query, Read, Refusal, Status};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::tempdir;

fn recipe(custody: &str) -> Recipe {
    serde_json::from_value(json!({
        "corpus": "portable-toy",
        "scope": "Synthetic portable package tests",
        "custody": custody,
        "split_headings": false,
        "ontology": { "fields": { "record.cost": "Many", "record.note": "Many" } },
        "rules": [
            {
                "field": "record.cost",
                "pattern": "cost (?<value>£[0-9]+)",
                "subject": "record"
            }
        ]
    }))
    .unwrap()
}

fn docs(custody: Custody) -> Vec<Document> {
    vec![
        Document {
            id: "a".into(),
            origin: "a.md".into(),
            custody: custody.clone(),
            metadata: BTreeMap::from([("edition".into(), "A".into())]),
            text: "First record cost £10\n\nSecond paragraph mentions tram and river.".into(),
        },
        Document {
            id: "b".into(),
            origin: "b.md".into(),
            custody: custody.clone(),
            metadata: BTreeMap::new(),
            text: "Another record cost £20\n\nUnicode Zürich tram café.".into(),
        },
        Document {
            id: "c".into(),
            origin: "c.md".into(),
            custody,
            metadata: BTreeMap::new(),
            text: "Third record has no cost but mentions tram.".into(),
        },
    ]
}

fn embeddings(snapshot: &Snapshot) -> Embeddings {
    let passages = snapshot.passages();
    let vectors = vec![
        vec![1.0, 0.0, 0.0],
        vec![0.6, 0.8, 0.0],
        vec![0.0, 1.0, 0.0],
        vec![0.6, 0.8, 0.0],
        vec![0.0, 0.0, 1.0],
    ];
    assert_eq!(passages.len(), vectors.len());
    Embeddings {
        stamp: EmbeddingStamp {
            encoder: "toy-encoder/1".into(),
            normalization: Normalization::L2,
            dimension: 3,
            pin: snapshot.reference().clone(),
        },
        vectors: passages
            .into_iter()
            .zip(vectors)
            .map(|(passage, vector)| PassageEmbedding {
                document_id: passage.document_id,
                passage_id: passage.passage_id,
                vector,
            })
            .collect(),
    }
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &to.join(entry.file_name()));
        } else {
            fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
        }
    }
}

fn hash_bytes(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Rewrite the manifest bytes and return the matching reference, so only the
/// semantic check under test can refuse the package.
fn rewrite_manifest(package: &Path, change: impl FnOnce(&mut Value)) -> CorpusRef {
    let path = package.join("manifest.json");
    let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    change(&mut value);
    let bytes = serde_json::to_vec(&value).unwrap();
    fs::write(&path, &bytes).unwrap();
    CorpusRef {
        version: value["version"].as_u64().unwrap() as u32,
        corpus: value["corpus"].as_str().unwrap().to_string(),
        revision: hash_bytes(&bytes),
    }
}

fn python_check(package: &Path, reference: &CorpusRef, scratch: &Path) -> std::process::Output {
    let ref_path = scratch.join("reference.json");
    fs::write(&ref_path, serde_json::to_vec(reference).unwrap()).unwrap();
    let script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../quality/rewrite/verify_layers.py");
    Command::new("python3")
        .arg(script)
        .arg(package)
        .arg("--reference")
        .arg(ref_path)
        .output()
        .unwrap()
}

#[test]
fn export_requires_license_and_sufficient_grant_and_promotes_privately() {
    let temp = tempdir().unwrap();
    let store = Store::new(temp.path().join("store"));
    let source = store
        .build(&recipe("Personal"), docs(Custody::Personal))
        .unwrap();
    let at = source.reference().clone();
    let out = temp.path().join("package");

    let blank = ExportOptions {
        license: "   ".into(),
        grant: Grant::Personal,
        embeddings: None,
    };
    let err = store.export(&at, &blank, &out).unwrap_err();
    assert!(format!("{err:#}").contains("license"), "{err:#}");
    assert!(!out.exists(), "refused export must not leave a package");

    let denied = ExportOptions {
        license: "CC0-1.0".into(),
        grant: Grant::Public,
        embeddings: None,
    };
    let err = store.export(&at, &denied, &out).unwrap_err();
    let text = format!("{err:#}");
    assert!(text.contains("grant"), "{text}");
    assert!(text.contains("Personal"), "{text}");
    assert!(!out.exists());

    let allowed = ExportOptions {
        license: "CC0-1.0".into(),
        grant: Grant::Personal,
        embeddings: None,
    };
    let portable = store.export(&at, &allowed, &out).unwrap();
    Store::verify_package(&out, &portable).unwrap();
    let manifest: Value =
        serde_json::from_slice(&fs::read(out.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["license"], "CC0-1.0");
    assert_eq!(manifest["grant"], "Personal");
    let numbering = manifest["numbering"].as_array().unwrap();
    assert_eq!(numbering.len(), 3);
    for (position, entry) in numbering.iter().enumerate() {
        assert_eq!(entry["number"], position + 1);
    }
    assert_eq!(numbering[0]["id"], "a");
    assert_eq!(numbering[1]["id"], "b");
    assert_eq!(numbering[2]["id"], "c");
    assert!(manifest["embed_space"].is_null());

    let err = store.export(&at, &allowed, &out).unwrap_err();
    assert!(format!("{err:#}").contains("already exists"), "{err:#}");

    // A forged grant that does not release Personal custody refuses even with
    // a recomputed manifest digest.
    let forged_grant = temp.path().join("forged-grant");
    copy_tree(&out, &forged_grant);
    let forged = rewrite_manifest(&forged_grant, |m| m["grant"] = json!("Public"));
    let err = Store::verify_package(&forged_grant, &forged).unwrap_err();
    assert!(format!("{err:#}").contains("grant"), "{err:#}");

    let no_license = temp.path().join("no-license");
    copy_tree(&out, &no_license);
    let forged = rewrite_manifest(&no_license, |m| {
        m.as_object_mut().unwrap().remove("license");
    });
    let err = Store::verify_package(&no_license, &forged).unwrap_err();
    assert!(format!("{err:#}").contains("license"), "{err:#}");

    let no_grant = temp.path().join("no-grant");
    copy_tree(&out, &no_grant);
    let forged = rewrite_manifest(&no_grant, |m| {
        m.as_object_mut().unwrap().remove("grant");
    });
    let err = Store::verify_package(&no_grant, &forged).unwrap_err();
    assert!(format!("{err:#}").contains("grant"), "{err:#}");

    // Public custody is released by the Public grant.
    let public_store = Store::new(temp.path().join("public-store"));
    let public_source = public_store
        .build(&recipe("Public"), docs(Custody::Public))
        .unwrap();
    let public_out = temp.path().join("public-package");
    let public_at = public_store
        .export(
            public_source.reference(),
            &ExportOptions {
                license: "CC0-1.0".into(),
                grant: Grant::Public,
                embeddings: None,
            },
            &public_out,
        )
        .unwrap();
    Store::verify_package(&public_out, &public_at).unwrap();
}

#[test]
fn refuses_wrong_version_renumbering_and_damaged_layers() {
    let temp = tempdir().unwrap();
    let store = Store::new(temp.path().join("store"));
    let source = store
        .build(&recipe("Public"), docs(Custody::Public))
        .unwrap();
    let package = temp.path().join("package");
    let portable = store
        .export(
            source.reference(),
            &ExportOptions {
                license: "CC0-1.0".into(),
                grant: Grant::Public,
                embeddings: None,
            },
            &package,
        )
        .unwrap();
    Store::verify_package(&package, &portable).unwrap();

    let mut wrong_version = portable.clone();
    wrong_version.version = 2;
    let err = Store::verify_package(&package, &wrong_version).unwrap_err();
    assert!(format!("{err:#}").contains("layout"), "{err:#}");
    let bad_version = temp.path().join("bad-version");
    copy_tree(&package, &bad_version);
    let forged = rewrite_manifest(&bad_version, |m| m["version"] = json!(2));
    let err = Store::verify_package(&bad_version, &forged).unwrap_err();
    assert!(format!("{err:#}").contains("layout"), "{err:#}");

    // Renumbering records refuses even when the manifest digest is recomputed.
    let renumbered = temp.path().join("renumbered");
    copy_tree(&package, &renumbered);
    let forged = rewrite_manifest(&renumbered, |m| {
        let numbering = m["numbering"].as_array_mut().unwrap();
        numbering.swap(0, 1);
        numbering[0]["number"] = json!(1);
        numbering[1]["number"] = json!(2);
    });
    let err = Store::verify_package(&renumbered, &forged).unwrap_err();
    assert!(format!("{err:#}").contains("numbering"), "{err:#}");

    let changed_id = temp.path().join("changed-id");
    copy_tree(&package, &changed_id);
    let forged = rewrite_manifest(&changed_id, |m| m["numbering"][1]["id"] = json!("zzz"));
    let err = Store::verify_package(&changed_id, &forged).unwrap_err();
    assert!(format!("{err:#}").contains("numbering"), "{err:#}");

    let damaged = temp.path().join("damaged");
    copy_tree(&package, &damaged);
    let mut bytes = fs::read(damaged.join("documents.parquet")).unwrap();
    bytes[0] ^= 0xff;
    fs::write(damaged.join("documents.parquet"), bytes).unwrap();
    let err = Store::verify_package(&damaged, &portable).unwrap_err();
    assert!(
        format!("{err:#}").contains("document digest mismatch"),
        "{err:#}"
    );
    let dest = Store::new(temp.path().join("install"));
    assert!(dest.install(&damaged, &portable).is_err());
    assert!(
        !temp.path().join("install").join("CURRENT").exists(),
        "failed install must not publish CURRENT"
    );
}

#[test]
fn portable_reinstall_restores_parity_without_inference() {
    let temp = tempdir().unwrap();
    let store = Store::new(temp.path().join("store"));
    let source = store
        .build(&recipe("Personal"), docs(Custody::Personal))
        .unwrap();
    let source_at = source.reference().clone();
    let embeddings = embeddings(&source);
    let package = temp.path().join("package");
    let portable_at = store
        .export(
            &source_at,
            &ExportOptions {
                license: "CC-BY-4.0".into(),
                grant: Grant::Personal,
                embeddings: Some(embeddings.clone()),
            },
            &package,
        )
        .unwrap();
    assert_ne!(
        portable_at.revision, source_at.revision,
        "portable identity binds the licence, grant, numbering and embeddings"
    );
    Store::verify_package(&package, &portable_at).unwrap();

    let out = python_check(&package, &portable_at, temp.path());
    assert!(
        out.status.success(),
        "python verifier: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "passed");

    let broken = temp.path().join("broken");
    copy_tree(&package, &broken);
    let mut bytes = fs::read(broken.join("embeddings.json")).unwrap();
    bytes[0] ^= 0xff;
    fs::write(broken.join("embeddings.json"), bytes).unwrap();
    let out = python_check(&broken, &portable_at, temp.path());
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("embeddings.json"), "{err}");

    let mut wrong = portable_at.clone();
    wrong.revision = "0".repeat(64);
    let out = python_check(&package, &wrong, temp.path());
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("wrong snapshot"));

    let installed_store = Store::new(temp.path().join("installed"));
    let installed = installed_store.install(&package, &portable_at).unwrap();
    assert_eq!(installed.reference(), &portable_at);
    assert_eq!(installed.documents(), source.documents());
    let stored = installed
        .stored_embeddings()
        .expect("stored embeddings restored");
    assert_eq!(stored.stamp.pin, portable_at);
    assert_eq!(stored.stamp.encoder, "toy-encoder/1");
    assert_eq!(stored.stamp.normalization, Normalization::L2);
    assert_eq!(stored.stamp.dimension, 3);
    assert_eq!(stored.vectors, embeddings.vectors);

    let query = Query::field("record.cost");
    let before = source.query(&query).unwrap();
    let after = installed.query(&query).unwrap();
    assert_eq!(before.status, Status::Stated);
    assert_eq!(after.status, before.status);
    assert_eq!(after.coverage, before.coverage);
    assert_eq!(after.rows.len(), before.rows.len());
    assert_eq!(after.rows.len(), 2);
    for (old, new) in before.rows.iter().zip(&after.rows) {
        assert_eq!(new.fact, old.fact);
        assert_eq!(new.cite.document, old.cite.document);
        assert_eq!(new.cite.record_hash, old.cite.record_hash);
        assert_eq!(new.cite.quote_hash, old.cite.quote_hash);
        assert_eq!(
            (new.cite.start, new.cite.end),
            (old.cite.start, old.cite.end)
        );
        assert_eq!(new.cite.at, portable_at);
        assert_eq!(old.cite.at, source_at);
        let mut mapped = old.clone();
        mapped.cite.at = portable_at.clone();
        assert_eq!(new, &mapped);
        assert_eq!(
            installed.reopen(&new.cite).unwrap(),
            source.reopen(&old.cite).unwrap()
        );
    }
    let filtered = Query {
        field: "record.cost".into(),
        subject: None,
        value: Some("£20".into()),
    };
    assert_eq!(
        installed
            .query(&filtered)
            .unwrap()
            .rows
            .iter()
            .map(|row| row.fact.clone())
            .collect::<Vec<_>>(),
        source
            .query(&filtered)
            .unwrap()
            .rows
            .iter()
            .map(|row| row.fact.clone())
            .collect::<Vec<_>>()
    );

    let source_meaning = VectorQuery {
        stamp: EmbeddingStamp {
            encoder: "toy-encoder/1".into(),
            normalization: Normalization::L2,
            dimension: 3,
            pin: source_at.clone(),
        },
        vector: vec![1.0, 0.0, 0.0],
        min_score: None,
    };
    let installed_meaning = VectorQuery {
        stamp: EmbeddingStamp {
            pin: portable_at.clone(),
            ..source_meaning.stamp.clone()
        },
        vector: source_meaning.vector.clone(),
        min_score: None,
    };
    let source_request = SearchRequest {
        words: Some("tram".into()),
        meaning: Some(source_meaning),
        embeddings: Some(embeddings),
        limit: 10,
    };
    let installed_request = SearchRequest {
        words: Some("tram".into()),
        meaning: Some(installed_meaning.clone()),
        embeddings: None,
        limit: 10,
    };
    let source_result = source.search(&source_request).unwrap();
    let installed_result = installed.search_restored(&installed_request).unwrap();
    assert_eq!(source_result.pin, source_at);
    assert_eq!(installed_result.pin, portable_at);
    assert_eq!(installed_result.word, source_result.word);
    assert_eq!(installed_result.meaning, source_result.meaning);
    assert_eq!(installed_result.word.state, RetrievalState::Hits);
    assert_eq!(installed_result.meaning.state, RetrievalState::Hits);
    assert_eq!(installed_result.meaning.hits[0].passage_id, "a#paragraph-1");
    assert_eq!(installed_result.meaning.hits[0].score, 1.0);

    let mut source_page = source_request;
    source_page.limit = 2;
    let mut installed_page = installed_request;
    installed_page.limit = 2;
    let source_page = source.search(&source_page).unwrap();
    let installed_page = installed.search_restored(&installed_page).unwrap();
    assert_eq!(installed_page.word.hits, source_page.word.hits);
    assert_eq!(installed_page.meaning.hits, source_page.meaning.hits);

    let empty = installed
        .search_restored(&SearchRequest {
            words: None,
            meaning: None,
            embeddings: None,
            limit: 5,
        })
        .unwrap();
    assert_eq!(empty.word.state, RetrievalState::Skipped);
    assert_eq!(empty.meaning.state, RetrievalState::Skipped);
    let zero_words = installed
        .search_restored(&SearchRequest {
            words: Some("missing".into()),
            meaning: None,
            embeddings: None,
            limit: 5,
        })
        .unwrap();
    assert_eq!(zero_words.word.state, RetrievalState::ZeroHits);
    assert_eq!(zero_words.word.total_inspected, 5);
    let mut strict = installed_meaning;
    strict.min_score = Some(1.5);
    let zero_meaning = installed
        .search_restored(&SearchRequest {
            words: Some("tram".into()),
            meaning: Some(strict),
            embeddings: None,
            limit: 5,
        })
        .unwrap();
    assert_eq!(zero_meaning.meaning.state, RetrievalState::ZeroHits);
    assert_eq!(zero_meaning.meaning.total_inspected, 5);
    assert!(zero_meaning.meaning.hits.is_empty());

    // A package without an embedding space installs with meaning explicitly
    // absent, while word lookup still works.
    let plain_package = temp.path().join("plain");
    let plain_at = store
        .export(
            &source_at,
            &ExportOptions {
                license: "CC0-1.0".into(),
                grant: Grant::Personal,
                embeddings: None,
            },
            &plain_package,
        )
        .unwrap();
    let plain = Store::new(temp.path().join("plain-install"))
        .install(&plain_package, &plain_at)
        .unwrap();
    assert!(plain.stored_embeddings().is_none());
    let absent = plain
        .search_restored(&SearchRequest {
            words: Some("tram".into()),
            meaning: Some(VectorQuery {
                stamp: EmbeddingStamp {
                    encoder: "toy-encoder/1".into(),
                    normalization: Normalization::L2,
                    dimension: 3,
                    pin: plain_at,
                },
                vector: vec![1.0, 0.0, 0.0],
                min_score: None,
            }),
            embeddings: None,
            limit: 5,
        })
        .unwrap();
    assert_eq!(absent.meaning.state, RetrievalState::Absent);
    assert_eq!(absent.word.state, RetrievalState::Hits);
}

#[test]
fn encoder_mismatch_damaged_embeddings_and_local_v1_shape() {
    let temp = tempdir().unwrap();
    let store = Store::new(temp.path().join("store"));
    let source = store
        .build(&recipe("Personal"), docs(Custody::Personal))
        .unwrap();
    let source_at = source.reference().clone();
    let embeddings = embeddings(&source);
    let package = temp.path().join("package");
    let portable_at = store
        .export(
            &source_at,
            &ExportOptions {
                license: "CC0-1.0".into(),
                grant: Grant::Personal,
                embeddings: Some(embeddings),
            },
            &package,
        )
        .unwrap();
    let installed = Store::new(temp.path().join("installed"))
        .install(&package, &portable_at)
        .unwrap();

    // Same width, unrelated encoder identity refuses.
    let other = VectorQuery {
        stamp: EmbeddingStamp {
            encoder: "other-encoder/1".into(),
            normalization: Normalization::L2,
            dimension: 3,
            pin: portable_at.clone(),
        },
        vector: vec![1.0, 0.0, 0.0],
        min_score: None,
    };
    let err = installed
        .search_restored(&SearchRequest {
            words: None,
            meaning: Some(other),
            embeddings: None,
            limit: 5,
        })
        .unwrap_err();
    assert!(
        matches!(err, Refusal::Invalid(ref message) if message.contains("encoder")),
        "{err:?}"
    );
    let raw = VectorQuery {
        stamp: EmbeddingStamp {
            encoder: "toy-encoder/1".into(),
            normalization: Normalization::None,
            dimension: 3,
            pin: portable_at.clone(),
        },
        vector: vec![1.0, 0.0, 0.0],
        min_score: None,
    };
    let err = installed
        .search_restored(&SearchRequest {
            words: None,
            meaning: Some(raw),
            embeddings: None,
            limit: 5,
        })
        .unwrap_err();
    assert!(
        matches!(err, Refusal::Invalid(ref message) if message.contains("normalization")),
        "{err:?}"
    );

    let damaged = temp.path().join("damaged");
    copy_tree(&package, &damaged);
    let mut bytes = fs::read(damaged.join("embeddings.json")).unwrap();
    bytes.push(b' ');
    fs::write(damaged.join("embeddings.json"), bytes).unwrap();
    let err = Store::verify_package(&damaged, &portable_at).unwrap_err();
    assert!(
        format!("{err:#}").contains("embedding layer digest mismatch"),
        "{err:#}"
    );
    let dest = Store::new(temp.path().join("dest"));
    assert!(dest.install(&damaged, &portable_at).is_err());
    assert!(!temp.path().join("dest").join("CURRENT").exists());

    let mismatched = temp.path().join("mismatched");
    copy_tree(&package, &mismatched);
    let forged = rewrite_manifest(&mismatched, |m| {
        m["embed_space"]["encoder"] = json!("other-encoder/1")
    });
    let err = Store::verify_package(&mismatched, &forged).unwrap_err();
    assert!(format!("{err:#}").contains("embedding space"), "{err:#}");

    // A local v1 package keeps its original manifest shape and still verifies.
    let local_package = temp.path().join("local");
    store.pack(&source_at, &local_package).unwrap();
    Store::verify_package(&local_package, &source_at).unwrap();
    let manifest: Value =
        serde_json::from_slice(&fs::read(local_package.join("manifest.json")).unwrap()).unwrap();
    for key in ["license", "grant", "numbering", "embeddings"] {
        assert!(
            manifest.get(key).is_none(),
            "local v1 manifest must not carry {key}"
        );
    }
    assert!(manifest["embed_space"].is_null());
    let out = python_check(&local_package, &source_at, temp.path());
    assert!(
        out.status.success(),
        "python verifier local: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let local = Store::new(temp.path().join("local-install"))
        .install(&local_package, &source_at)
        .unwrap();
    assert!(local.stored_embeddings().is_none());
    let meaning = VectorQuery {
        stamp: EmbeddingStamp {
            encoder: "toy-encoder/1".into(),
            normalization: Normalization::L2,
            dimension: 3,
            pin: source_at,
        },
        vector: vec![1.0, 0.0, 0.0],
        min_score: None,
    };
    let absent = local
        .search_restored(&SearchRequest {
            words: Some("tram".into()),
            meaning: Some(meaning),
            embeddings: None,
            limit: 5,
        })
        .unwrap();
    assert_eq!(absent.meaning.state, RetrievalState::Absent);
    assert_eq!(absent.word.state, RetrievalState::Hits);
}
