// SPDX-License-Identifier: AGPL-3.0-or-later
//! The atlas's seed table in a package: `ontology/seeds/atoms-ann.parquet`,
//! one row an atom (`key`, its id; `embedding`, its vector as 2-byte halves,
//! the published element of the embeddings layer), and beside it the
//! population marker the table was built under, byte for byte.
//!
//! Why it travels: the seed table is what a search by meaning over the graph
//! starts from (grounding, the claims map), and it is the publisher's
//! embedder's vectors of the atoms. An install already requires that embed
//! space (`install::check_embed_space`), so the vectors are as good on the
//! installing machine as the chunks' are. Built there instead, sep-all's
//! ~196k atoms took ~3 h on a 4-slot llama-server (2026-12-19), against a
//! ~400 MB download. A package without the file installs as before, and the
//! table is embedded on the installing machine.
//!
//! Only a table that is fresh for its atlas (`ann_table_is_fresh`: written
//! after `atoms.json`, under the population the atlas's own map names) is
//! published; a stale one is left out rather than shipped as current.

use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use arrow_array::{Array, ArrayRef, FixedSizeListArray, Float16Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema};
use half::f16;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::arrow::ArrowWriter;
use parquet::basic::Compression;
use parquet::file::properties::WriterProperties;

use crate::enrichment::atlas::ann_store::{ann_table_dir, ann_table_is_fresh};
use crate::enrichment::atlas::seed_population::POPULATION_FILE;
use crate::error::{Error, Result};
use corpus_engine_atlas_reader::ann_store::AnnSeedTable;

/// Where a package keeps the seed table: beside the families, not one.
pub const SEEDS_DIR: &str = "ontology/seeds";
/// The seed table's file in [`SEEDS_DIR`].
pub const SEEDS_FILE: &str = "atoms-ann.parquet";
const ROW_GROUP_ROWS: usize = 4096;

/// Write `atlas_dir`'s seed table to `dest_dir` (`SEEDS_FILE` and the
/// population marker). `None` when there is no fresh table to publish.
/// Returns the rows written.
pub async fn write_seeds(atlas_dir: &Path, dest_dir: &Path) -> Result<Option<u64>> {
    if !ann_table_dir(atlas_dir).is_dir() || !ann_table_is_fresh(atlas_dir) {
        return Ok(None);
    }
    let table = AnnSeedTable::open_for_atlas(atlas_dir)
        .await
        .map_err(Error::Database)?;
    let mut rows = table.all_rows().await.map_err(Error::Database)?;
    if rows.is_empty() {
        return Ok(None);
    }
    // Sorted, so the same table publishes the same bytes.
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    let dim = rows[0].1.len();
    if let Some((key, v)) = rows.iter().find(|(_, v)| v.len() != dim) {
        return Err(Error::InvalidInput(format!(
            "publish refused: the seed table's {key} has {} dimensions, the first row {dim}",
            v.len()
        )));
    }
    std::fs::create_dir_all(dest_dir)?;
    let schema = Arc::new(Schema::new(vec![
        Field::new("key", DataType::Utf8, false),
        Field::new(
            "embedding",
            DataType::FixedSizeList(
                Arc::new(Field::new("item", DataType::Float16, true)),
                dim as i32,
            ),
            false,
        ),
    ]));
    let props = WriterProperties::builder()
        .set_compression(Compression::SNAPPY)
        .set_max_row_group_size(ROW_GROUP_ROWS)
        .build();
    let file = File::create(dest_dir.join(SEEDS_FILE))?;
    let mut writer = ArrowWriter::try_new(file, schema.clone(), Some(props))
        .map_err(|e| Error::Serialization(format!("seed table writer: {e}")))?;
    for part in rows.chunks(ROW_GROUP_ROWS) {
        let keys = StringArray::from_iter_values(part.iter().map(|(k, _)| k.as_str()));
        let flat: Vec<f16> = part
            .iter()
            .flat_map(|(_, v)| v.iter().copied().map(f16::from_f32))
            .collect();
        let list = FixedSizeListArray::new(
            Arc::new(Field::new("item", DataType::Float16, true)),
            dim as i32,
            Arc::new(Float16Array::from(flat)) as ArrayRef,
            None,
        );
        let batch = RecordBatch::try_new(schema.clone(), vec![Arc::new(keys), Arc::new(list)])
            .map_err(|e| Error::Serialization(format!("seed table batch: {e}")))?;
        writer
            .write(&batch)
            .map_err(|e| Error::Serialization(format!("seed table write: {e}")))?;
    }
    writer
        .close()
        .map_err(|e| Error::Serialization(format!("seed table close: {e}")))?;
    std::fs::copy(
        atlas_dir.join(POPULATION_FILE),
        dest_dir.join(POPULATION_FILE),
    )?;
    Ok(Some(rows.len() as u64))
}

/// Restore a package's seed table (`src_dir` as [`write_seeds`] wrote it)
/// into `atlas_dir`, whose `atoms.json` is already in place: the table, then
/// its population marker, so neither is older than what it describes.
/// `None` when the package carries none. Returns the rows restored.
pub async fn restore_seeds(src_dir: &Path, atlas_dir: &Path) -> Result<Option<u64>> {
    let src = src_dir.join(SEEDS_FILE);
    if !src.is_file() {
        return Ok(None);
    }
    let reader = ParquetRecordBatchReaderBuilder::try_new(File::open(&src)?)
        .and_then(|b| b.build())
        .map_err(|e| Error::Database(format!("seed table {}: {e}", src.display())))?;
    let mut rows: Vec<(String, Vec<f32>)> = Vec::new();
    for batch in reader {
        let batch = batch.map_err(|e| Error::Database(format!("seed table batch: {e}")))?;
        let keys = batch
            .column_by_name("key")
            .and_then(|c| c.as_any().downcast_ref::<StringArray>())
            .ok_or_else(|| Error::Database("seed table: no key column".into()))?;
        let list = batch
            .column_by_name("embedding")
            .and_then(|c| c.as_any().downcast_ref::<FixedSizeListArray>())
            .ok_or_else(|| Error::Database("seed table: no embedding column".into()))?;
        for i in 0..batch.num_rows() {
            let values = list.value(i);
            let values = values
                .as_any()
                .downcast_ref::<Float16Array>()
                .ok_or_else(|| Error::Database("seed table: embedding is not float16".into()))?;
            rows.push((
                keys.value(i).to_string(),
                (0..values.len())
                    .map(|j| values.value(j).to_f32())
                    .collect(),
            ));
        }
    }
    if rows.is_empty() {
        return Err(Error::InvalidInput(
            "install refused: the seed table has no rows".into(),
        ));
    }
    let dir = ann_table_dir(atlas_dir);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(&dir)?;
    AnnSeedTable::build(&dir, &rows)
        .await
        .map_err(Error::Database)?;
    let marker = src_dir.join(POPULATION_FILE);
    if marker.is_file() {
        std::fs::copy(&marker, atlas_dir.join(POPULATION_FILE))?;
    }
    Ok(Some(rows.len() as u64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enrichment::atlas::context_loader::backfill_ann;
    use crate::enrichment::atlas::context_loader::AtlasContextFilter;
    use crate::types::EmbedFn;

    fn embed() -> EmbedFn {
        Arc::new(|text: &str| {
            let n = text.len() as f32;
            Box::pin(async move { Ok(vec![n / 100.0, 0.5, 0.25, 0.125]) })
        })
    }

    fn atoms_json() -> String {
        let atoms: Vec<String> = (0..3)
            .map(|i| {
                format!(
                    r#"{{"atom_type":"Entity","data":{{"id":"entity-{i:04}","canonical_name":"logbook {i}","entity_type":"work","first_appearance":{{"chunk_id":"sec_00001","passage_preview":"p"}},"description":"A physical record kept by the front door, number {i}.","salience":0.33,"enrichment_depth":"extracted","provenance":{{"signal_kind":"llm_batch"}}}}}}"#
                )
            })
            .collect();
        format!(r#"{{"schema_version":"2","atoms":[{}]}}"#, atoms.join(","))
    }

    fn filter() -> AtlasContextFilter {
        AtlasContextFilter {
            min_description_chars: 10,
            depth_allowlist: vec!["extracted".into()],
            max_entries: None,
            top_k: 3,
            include_claims: false,
            include_tensions: false,
            include_configurations: false,
            include_declared_claim_types: false,
            seed_kinds: None,
        }
    }

    async fn sorted_rows(atlas: &Path) -> Vec<(String, Vec<f32>)> {
        let mut rows = AnnSeedTable::open_for_atlas(atlas)
            .await
            .unwrap()
            .all_rows()
            .await
            .unwrap();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        rows
    }

    /// A fresh seed table travels in the package and comes back fresh, the
    /// same keys and (to a half's precision) the same vectors.
    #[tokio::test]
    async fn a_fresh_seed_table_is_published_and_restored_fresh() {
        let tmp = tempfile::tempdir().unwrap();
        let from = tmp.path().join("from/atlas");
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join("atoms.json"), atoms_json()).unwrap();
        backfill_ann(&embed(), &from, "t", &filter()).await.unwrap();
        assert!(ann_table_is_fresh(&from));

        let package = tmp.path().join("package").join(SEEDS_DIR);
        assert_eq!(write_seeds(&from, &package).await.unwrap(), Some(3));

        let to = tmp.path().join("to/atlas");
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(to.join("atoms.json"), atoms_json()).unwrap();
        assert_eq!(restore_seeds(&package, &to).await.unwrap(), Some(3));
        assert!(ann_table_is_fresh(&to), "a restored table reads as fresh");

        let (a, b) = (sorted_rows(&from).await, sorted_rows(&to).await);
        assert_eq!(
            a.iter().map(|r| &r.0).collect::<Vec<_>>(),
            b.iter().map(|r| &r.0).collect::<Vec<_>>()
        );
        for ((_, x), (_, y)) in a.iter().zip(&b) {
            for (p, q) in x.iter().zip(y) {
                assert!((p - q).abs() < 1e-3, "{p} vs {q}");
            }
        }
    }

    /// A table older than its atoms is not the atoms' table: not published.
    #[tokio::test]
    async fn a_stale_seed_table_is_not_published() {
        let tmp = tempfile::tempdir().unwrap();
        let from = tmp.path().join("atlas");
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join("atoms.json"), atoms_json()).unwrap();
        backfill_ann(&embed(), &from, "t", &filter()).await.unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(from.join("atoms.json"), atoms_json()).unwrap();
        let package = tmp.path().join("package");
        assert_eq!(write_seeds(&from, &package).await.unwrap(), None);
        assert!(!package.join(SEEDS_FILE).exists());
    }

    /// A package with no seed table restores nothing and is no error.
    #[tokio::test]
    async fn a_package_without_a_seed_table_restores_none() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(
            restore_seeds(&tmp.path().join("none"), tmp.path())
                .await
                .unwrap(),
            None
        );
    }
}
