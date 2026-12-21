// SPDX-License-Identifier: AGPL-3.0-or-later
//! Published layers carry the reader's verdict on each document and none of
//! its words (`read_account`, docs/OPEN_LAYERS.md section 9, "The reader's
//! account"), and a layer install restores it beside the records.

use corpus_engine::layer_paths::{MANIFEST_KEY, SOURCE_ROOT};
use corpus_engine::read_account::{ReadAccount, ACCOUNT_FILE};

use super::layer_paths_e2e::{built, doc_ids, install, notes, publish_from, ID};

#[tokio::test]
async fn the_readers_account_is_published_without_its_words_and_an_install_restores_it() {
    let dir = tempfile::tempdir().unwrap();
    let (_, recipe) = built(dir.path()).await;
    let root = dir.path().join("indexes").join(ID);
    // The graph a resolve made of the read, and the read itself: the Phase 1
    // cache, with a reason and a question in the reader's own words.
    std::fs::create_dir_all(root.join("atlas")).unwrap();
    std::fs::write(
        root.join("atlas").join("atoms.json"),
        br#"{"schema_version":"2.0","atoms":[]}"#,
    )
    .unwrap();
    let ids = doc_ids(&root);
    let enrichment = dir.path().join("enrichment");
    let cache = enrichment.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let read = serde_json::json!({
        "schema_version": 1,
        "pipeline_id": "atlas",
        "written_at": "2026-12-20T00:00:00Z",
        "questions_by_chapter": [{
            "chapter_id": "sec-1",
            "questions": ["QUESTION WORDS the reader raised?"],
            "section_extraction": {
                "section_id": "sec-1",
                "enrichment_depth": "extracted",
                "document_read": {
                    "contract_fingerprint": "abc",
                    "documents": [
                        {"document_id": ids[0], "status": "read"},
                        {"document_id": ids[1], "status": "could_not_judge",
                         "reason": "REASON WORDS the reader gave"}
                    ]
                }
            }
        }]
    });
    std::fs::write(cache.join("questions.json"), read.to_string()).unwrap();
    std::fs::write(
        cache.join("questions.model.json"),
        r#"{"model":"a-reader"}"#,
    )
    .unwrap();

    let (dest, report) =
        publish_from(dir.path(), recipe.clone(), Some(enrichment), "published").await;
    let carried = report
        .files
        .iter()
        .find(|f| f.layer == "account")
        .expect("the account is published");
    assert_eq!(carried.path, "ontology/account/read-account.json");
    assert_eq!(carried.rows, 2);
    let text = std::fs::read_to_string(dest.join(&carried.path)).unwrap();
    assert!(
        !text.contains("WORDS"),
        "the reader's words are published: {text}"
    );
    // Its documents are named as the layers name them, from the root.
    assert!(
        text.contains(&format!("\"file://{SOURCE_ROOT}/a.md\"")),
        "{text}"
    );
    assert!(!text.contains("home-ana"), "{text}");
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dest.join("cec-manifest.json")).unwrap()).unwrap();
    assert!(manifest[MANIFEST_KEY]["files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f == "ontology/account/read-account.json"));

    // Installed beside another copy of the source: restored, and named there.
    let other = notes(&dir.path().join("home-bo").join("papers"));
    let installed = install(&dest, &other, dir.path().join("here")).await;
    assert_eq!(installed.read_account, Some((2, 1)));
    let restored = ReadAccount::restored(&installed.dest.join("atlas"))
        .unwrap()
        .expect("restored");
    assert_eq!(restored.reader_model.as_deref(), Some("a-reader"));
    assert_eq!(
        restored.sections[0].documents.as_ref().unwrap()[0].document_id,
        format!("file://{}/a.md", other.display())
    );
    assert!(installed.dest.join("atlas").join(ACCOUNT_FILE).is_file());

    // Published with no read to give an account of: none is carried, and
    // the install reports none.
    let (bare, report) = publish_from(dir.path(), recipe, None, "published-bare").await;
    assert!(report.files.iter().all(|f| f.layer != "account"));
    let installed = install(&bare, &other, dir.path().join("bare")).await;
    assert_eq!(installed.read_account, None);
    assert!(!installed.dest.join("atlas").join(ACCOUNT_FILE).exists());
}
