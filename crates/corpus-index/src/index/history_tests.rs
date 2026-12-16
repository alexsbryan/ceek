// SPDX-License-Identifier: AGPL-3.0-or-later
//! The archive a refresh keeps (option (A), 2026-11-22): no archive is ever
//! replaced (a revisited snapshot under another key, a re-run with other rows,
//! successive refreshes), identical archives are one, a metadata-only revision
//! is a new snapshot, and a family not bound to the departing snapshot is not
//! labelled as it.

use std::path::{Path, PathBuf};

use super::*;
use crate::index::{
    CorpusIndex, DocumentRow, DocumentsLayerWriter, OntologyKey, OntologyLayerWriter, OntologyRow,
};

async fn index(dir: &Path, name: &str) -> PathBuf {
    let root = dir.join(name);
    CorpusIndex::create(&root, "c", "c", "m", 4, true, "MIT")
        .await
        .unwrap();
    root
}

fn documents(root: &Path, text: &str, revision: &str) {
    let mut w = DocumentsLayerWriter::open(root).unwrap();
    w.append([DocumentRow {
        doc_id: "repo:src/server.c".into(),
        text_sha256: Sha256Hash::of_str(text),
        title: None,
        url: None,
        text: text.into(),
        extractor: "jsonl@test".into(),
        source_sha256: None,
        custody: Some("public-web".into()),
        metadata: Some(format!(
            "{{\"revision\":\"{revision}\",\"path\":\"src/server.c\"}}"
        )),
        locators: None,
        ordinal: 0,
    }]);
    w.flush().unwrap();
}

/// A family key; `config` stands for the rule set or prompts the pass ran.
fn key(config: char) -> OntologyKey {
    OntologyKey {
        ontology_version: "1".into(),
        pass: "rules".into(),
        pass_version: "1".into(),
        config_sha256: config.to_string().repeat(64),
        model: "none".into(),
        input_fingerprint: "f".into(),
    }
}

/// Export a one-claim family under `key(config)` and bind it.
fn family(root: &Path, quote: &str, config: char) -> String {
    let mut w = OntologyLayerWriter::open(root, "atlas", key(config)).unwrap();
    w.append([OntologyRow {
        record_id: "claim-0001".into(),
        record_type: "atom".into(),
        kind: "Claim".into(),
        ontology_version: String::new(),
        doc_id: "repo:src/server.c".into(),
        ordinal: 0,
        chunk_id: None,
        start_char: None,
        end_char: None,
        quote: Some(quote.into()),
        payload: format!("{{\"content\":\"{quote}\"}}"),
        derived: true,
        provenance: None,
        custody: Some("public-web".into()),
        input_hash: "0".repeat(64),
        pass: String::new(),
        pass_version: String::new(),
        model: String::new(),
        config_sha256: String::new(),
    }
    .with_key(&key(config))]);
    w.flush().unwrap();
    bind_family(root, "atlas").unwrap()
}

/// `(snapshot, config, quote)` of every archived row.
fn archived(root: &Path) -> Vec<(String, String, String)> {
    let mut out: Vec<_> = archived_families(root)
        .unwrap()
        .into_iter()
        .flat_map(|(id, layer)| {
            let config = layer.key.config_sha256[..1].to_string();
            layer.rows.into_iter().map(move |r| {
                (
                    id.snapshot.clone(),
                    config.clone(),
                    r.quote.unwrap_or_default(),
                )
            })
        })
        .collect();
    out.sort();
    out
}

#[test]
fn a_record_digest_does_not_depend_on_key_order() {
    assert_eq!(
        record_sha256(Some(r#"{"a":1,"b":{"y":2,"x":[3,{"q":1,"p":2}]}}"#)),
        record_sha256(Some(
            r#"{ "b": {"x": [3, {"p": 2, "q": 1}], "y": 2}, "a": 1 }"#
        )),
    );
    assert_ne!(
        record_sha256(Some(r#"{"a":1}"#)),
        record_sha256(Some(r#"{"a":2}"#))
    );
    assert_ne!(record_sha256(None), record_sha256(Some("null-ish")));
}

#[tokio::test]
async fn identical_bytes_at_another_revision_are_another_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let a = index(dir.path(), "a").await;
    let c = index(dir.path(), "c").await;
    documents(&a, "int timeout = 5;", "a1");
    documents(&c, "int timeout = 5;", "c3");
    assert_ne!(
        source_snapshot(&a).unwrap().unwrap(),
        source_snapshot(&c).unwrap().unwrap(),
        "the same bytes under another revision's record is another snapshot"
    );
}

#[tokio::test]
async fn refresh_retains_prior_record_when_text_is_identical() {
    use crate::index::documents::{read_all, retain_revisions, revision_rows};

    let dir = tempfile::tempdir().unwrap();
    let a = index(dir.path(), "a").await;
    let b = index(dir.path(), "b").await;
    let text = "int timeout = 5;";
    documents(&a, text, "a1");
    documents(&b, text, "b2");

    let retained = retain_revisions(&a, &b).unwrap();
    let digest = Sha256Hash::of_str(text);
    let current = read_all(&b).unwrap();
    assert_eq!(current.len(), 1);
    let assert_record = |row: &DocumentRow, revision: &str| {
        assert_eq!(row.doc_id, "repo:src/server.c");
        assert_eq!(row.ordinal, 0);
        assert_eq!(row.text_sha256, digest);
        assert_eq!(row.text, text);
        let metadata: serde_json::Value =
            serde_json::from_str(row.metadata.as_deref().unwrap()).unwrap();
        assert_eq!(metadata["revision"], revision);
    };
    assert_record(&current[0], "b2");
    let archived = revision_rows(&b, &[digest].into_iter().collect()).unwrap();
    assert_eq!(
        archived.len(),
        1,
        "A's archived row is missing or duplicated after installing B"
    );
    assert_record(&archived[0], "a1");
    assert_eq!(retained, 1);
    assert_ne!(
        record_sha256(archived[0].metadata.as_deref()),
        record_sha256(current[0].metadata.as_deref())
    );
    assert_eq!(retain_revisions(&a, &b).unwrap(), 0, "replay is idempotent");
}

#[tokio::test]
async fn successive_refreshes_keep_every_archive_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let a = index(dir.path(), "a").await;
    documents(&a, "int timeout = 5;", "a1");
    let snap_a = family(&a, "int timeout = 5;", '0');
    let b = index(dir.path(), "b").await;
    documents(&b, "int timeout = timeout_read;", "b2");
    let report = archive_families(&a, &b).unwrap();
    assert_eq!(report.archived.len(), 1);
    assert_eq!(report.archived[0].snapshot, snap_a);
    let archive_a = report.archived[0].clone();
    let dir_a = snapshots_dir(&b)
        .join(&archive_a.snapshot)
        .join(&archive_a.archive)
        .join("ontology/atlas");
    let id_a = family_content_sha256(&dir_a).unwrap();

    let snap_b = family(&b, "int timeout = timeout_read;", '0');
    let c = index(dir.path(), "c").await;
    documents(&c, "int timeout = 5;", "c3");
    let report = archive_families(&b, &c).unwrap();
    assert_eq!(report.carried, vec![archive_a.clone()]);
    assert_eq!(report.archived[0].snapshot, snap_b);
    assert_eq!(
        archived(&c),
        {
            let mut w = vec![
                (snap_a.clone(), "0".into(), "int timeout = 5;".into()),
                (
                    snap_b.clone(),
                    "0".into(),
                    "int timeout = timeout_read;".into(),
                ),
            ];
            w.sort();
            w
        },
        "both snapshots' findings are held"
    );
    let carried = snapshots_dir(&c)
        .join(&archive_a.snapshot)
        .join(&archive_a.archive)
        .join("ontology/atlas");
    assert_eq!(
        family_content_sha256(&carried).unwrap(),
        id_a,
        "A's archive is carried byte for byte"
    );
    assert_ne!(source_snapshot(&c).unwrap().unwrap(), snap_a);
}

/// oc-eaagai's case: A -> B -> A again under another rule set -> D. The second
/// A shares the first's snapshot and family name; both must be held.
#[tokio::test]
async fn a_revisited_snapshot_under_another_key_keeps_both_archives() {
    let dir = tempfile::tempdir().unwrap();
    let x1 = index(dir.path(), "x1").await;
    documents(&x1, "int timeout = 5;", "a1");
    let snap_a = family(&x1, "int timeout = 5;", '0');
    let x2 = index(dir.path(), "x2").await;
    documents(&x2, "int timeout = timeout_read;", "b2");
    archive_families(&x1, &x2).unwrap();
    let snap_b = family(&x2, "int timeout = timeout_read;", '0');
    let x3 = index(dir.path(), "x3").await;
    documents(&x3, "int timeout = 5;", "a1");
    archive_families(&x2, &x3).unwrap();
    assert_eq!(
        family(&x3, "timeout is 5", '1'),
        snap_a,
        "the same sources again"
    );
    let x4 = index(dir.path(), "x4").await;
    documents(&x4, "int timeout = 9;", "d4");
    archive_families(&x3, &x4).unwrap();
    let mut want = vec![
        (
            snap_a.clone(),
            "0".to_string(),
            "int timeout = 5;".to_string(),
        ),
        (snap_a.clone(), "1".to_string(), "timeout is 5".to_string()),
        (
            snap_b,
            "0".to_string(),
            "int timeout = timeout_read;".to_string(),
        ),
    ];
    want.sort();
    assert_eq!(archived(&x4), want, "no archive was lost or replaced");
}

#[tokio::test]
async fn a_rerun_with_other_rows_is_another_archive_and_identical_ones_are_one() {
    let dir = tempfile::tempdir().unwrap();
    let new = index(dir.path(), "new").await;
    documents(&new, "int timeout = 9;", "d4");
    // The same snapshot and key, other rows: a re-run pass.
    let r1 = index(dir.path(), "r1").await;
    documents(&r1, "int timeout = 5;", "a1");
    family(&r1, "int timeout = 5;", '0');
    let r2 = index(dir.path(), "r2").await;
    documents(&r2, "int timeout = 5;", "a1");
    family(&r2, "timeout five", '0');
    archive_families(&r1, &new).unwrap();
    archive_families(&r2, &new).unwrap();
    assert_eq!(
        archived(&new).len(),
        2,
        "a re-run's other rows are their own archive"
    );
    // The identical family again: one archive, accepted after its key and files compare equal.
    let report = archive_families(&r1, &new).unwrap();
    assert_eq!(report.archived.len(), 1);
    assert_eq!(archived(&new).len(), 2, "an identical archive is held once");
}

#[tokio::test]
async fn an_unbound_or_stale_export_is_not_labelled_as_the_departing_build() {
    let dir = tempfile::tempdir().unwrap();
    let a = index(dir.path(), "a").await;
    documents(&a, "int timeout = 5;", "a1");
    let mut w = OntologyLayerWriter::open(&a, "atlas", key('0')).unwrap();
    w.append([OntologyRow {
        record_id: "claim-0001".into(),
        record_type: "atom".into(),
        kind: "Claim".into(),
        ontology_version: String::new(),
        doc_id: "repo:src/server.c".into(),
        ordinal: 0,
        chunk_id: None,
        start_char: None,
        end_char: None,
        quote: Some("int timeout = 5;".into()),
        payload: "{}".into(),
        derived: true,
        provenance: None,
        custody: Some("public-web".into()),
        input_hash: "0".repeat(64),
        pass: String::new(),
        pass_version: String::new(),
        model: String::new(),
        config_sha256: String::new(),
    }
    .with_key(&key('0'))]);
    w.flush().unwrap();
    let new = index(dir.path(), "new").await;
    documents(&new, "int timeout = timeout_read;", "b2");
    let report = archive_families(&a, &new).unwrap();
    assert!(report.archived.is_empty());
    assert!(
        report.not_archived[0].1.contains("never bound"),
        "{:?}",
        report.not_archived
    );

    // Bound, then the documents move on without a new export: the binding is stale.
    bind_family(&a, "atlas").unwrap();
    documents(&a, "int timeout = 7;", "a2");
    let report = archive_families(&a, &new).unwrap();
    assert!(report.archived.is_empty());
    assert!(
        report.not_archived[0].1.contains("stale export"),
        "{:?}",
        report.not_archived
    );
    assert!(
        archived_families(&new).unwrap().is_empty(),
        "nothing was archived"
    );
}

/// The snapshot order (2026-11-24): each update appends the snapshot it
/// left, an update in place reads and writes one file, a no-op update adds
/// nothing, and an index from before the order starts its list at the
/// departing snapshot.
#[tokio::test]
async fn the_snapshot_order_lists_each_departed_state_once_per_update() {
    let dir = tempfile::tempdir().unwrap();
    let a = index(dir.path(), "a").await;
    documents(&a, "int main(void) { return 0; }", "r1");
    let s1 = source_snapshot(&a).unwrap().unwrap();
    assert_eq!(
        snapshot_order(&a).unwrap(),
        None,
        "a build from before the order keeps none"
    );

    let b = index(dir.path(), "b").await;
    documents(&b, "int main(void) { return 1; }", "r2");
    let s2 = source_snapshot(&b).unwrap().unwrap();
    carry_snapshot_order(&a, &b, Some(&s1)).unwrap();
    assert_eq!(snapshot_order(&b).unwrap(), Some(vec![s1.clone()]));

    // A no-op update: the state did not change, so no step is added.
    carry_snapshot_order(&b, &b, Some(&s2)).unwrap();
    assert_eq!(snapshot_order(&b).unwrap(), Some(vec![s1.clone()]));

    // Carried on: b's order, then the snapshot b held.
    let c = index(dir.path(), "c").await;
    documents(&c, "int main(void) { return 2; }", "r3");
    carry_snapshot_order(&b, &c, Some(&s2)).unwrap();
    assert_eq!(snapshot_order(&c).unwrap(), Some(vec![s1, s2]));
}

/// A whole export clears the family already there only when nothing of it is
/// lost: a re-export of the same snapshot, or a family an archive under its own
/// snapshot holds byte for byte. A family bound to another snapshot that no
/// archive keeps is refused and left as it was (the promise 6 package held an
/// archived family beside the current one, EVIDENCE_LEDGER rung 9).
#[tokio::test]
async fn an_export_replaces_a_family_only_when_nothing_of_it_is_lost() {
    let dir = tempfile::tempdir().unwrap();
    let parts = |root: &Path| ontology_layer::shards(root, "atlas").unwrap().len();

    // The same snapshot, exported again: one family, not two.
    let a = index(dir.path(), "a").await;
    documents(&a, "int timeout = 5;", "a1");
    let s1 = family(&a, "timeout is 5", '1');
    assert!(matches!(
        make_room_for_export(&a, "atlas").unwrap(),
        ExportRoom::Cleared { bound: Some(ref b), shards: 1 } if *b == s1
    ));
    assert_eq!(parts(&a), 0);
    family(&a, "timeout is 5", '1');
    assert_eq!(parts(&a), 1, "a re-export is one family");

    // Bound to an older snapshot and archived under it: cleared.
    archive_families(&a, &a).unwrap();
    documents(&a, "int timeout = 9;", "a2");
    assert_ne!(source_snapshot(&a).unwrap().unwrap(), s1);
    assert!(matches!(
        make_room_for_export(&a, "atlas").unwrap(),
        ExportRoom::Cleared { bound: Some(ref b), .. } if *b == s1
    ));

    // Bound to an older snapshot no archive keeps: refused, nothing removed.
    let b = index(dir.path(), "b").await;
    documents(&b, "int timeout = 5;", "b1");
    family(&b, "timeout is 5", '1');
    documents(&b, "int timeout = 9;", "b2");
    let err = make_room_for_export(&b, "atlas").unwrap_err().to_string();
    assert!(err.contains("no archive keeps"), "{err}");
    assert_eq!(parts(&b), 1, "the unarchived family is left as it was");
}

/// The source snapshot is read from what the store holds (promise 9 query
/// time, 2026-11-30: recomputing it over 72,087 llama.cpp document rows was
/// about 14 of each query's 17 seconds). Computed once, it is kept beside the
/// shards with the shards it was computed over, and is the same value as one
/// computed from the rows. A layer whose shards changed (one added) is
/// recomputed; a missing cache is computed.
#[tokio::test]
async fn the_source_snapshot_is_read_from_the_cache_the_layer_keeps() {
    let dir = tempfile::tempdir().unwrap();
    let a = index(dir.path(), "a").await;
    documents(&a, "int main(void) { return 0; }", "r1");
    let from_rows = |root: &Path| {
        let mut lines: Vec<String> = crate::index::documents::read_all(root)
            .unwrap()
            .iter()
            .map(snapshot_line)
            .collect();
        lines.sort();
        lines.dedup();
        Sha256Hash::of_str(&lines.concat()).to_hex()
    };
    let cache = crate::index::documents::layer_dir(&a).join(SNAPSHOT_CACHE);
    assert!(!cache.exists());
    let computed = from_rows(&a);
    assert_eq!(source_snapshot(&a).unwrap().unwrap(), computed);
    assert!(cache.is_file(), "the computed snapshot is kept");
    assert_eq!(source_snapshot(&a).unwrap().unwrap(), computed);

    // Read, not recomputed: a cached value changed by hand is what returns.
    let held = std::fs::read_to_string(&cache).unwrap();
    std::fs::write(&cache, held.replace(&computed, &"0".repeat(64))).unwrap();
    assert_eq!(source_snapshot(&a).unwrap().unwrap(), "0".repeat(64));

    // A layer with another shard is not the one the cache describes.
    documents(&a, "int main(void) { return 2; }", "r2");
    let grown = from_rows(&a);
    assert_ne!(grown, computed);
    assert_eq!(source_snapshot(&a).unwrap().unwrap(), grown);
    std::fs::remove_file(&cache).unwrap();
    assert_eq!(
        source_snapshot(&a).unwrap().unwrap(),
        grown,
        "none: computed"
    );
}
