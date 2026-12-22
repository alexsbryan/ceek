use crate::graph::{GraphLayer, load_state};
use crate::{Index, Recipe, Snapshot};
use anyhow::{Context, Result, ensure};
use ceek_records::Finding;
use corpus_protocol::{CorpusRef, Document, VERSION};
use parquet::{
    data_type::{ByteArray, ByteArrayType},
    file::{
        reader::{FileReader, SerializedFileReader},
        writer::SerializedFileWriter,
    },
    record::RowAccessor,
    schema::parser::parse_message_type,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    sync::Arc,
};

const FILES: [&str; 4] = [
    "manifest.json",
    "documents.parquet",
    "recipe.json",
    "reading.json",
];
const GRAPH_FILE: &str = "graph.json";
pub(crate) fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub(crate) fn digest(value: &impl Serialize) -> String {
    hash(&serde_json::to_vec(value).expect("serializable record"))
}
pub(crate) fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    Ok(serde_json::from_slice(
        &fs::read(path).with_context(|| format!("missing {}", path.display()))?,
    )?)
}
pub(crate) fn atomic(path: &Path, value: &impl Serialize) -> Result<()> {
    let parent = path.parent().context("no parent")?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(&serde_json::to_vec(value)?)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    File::open(parent)?.sync_all()?;
    Ok(())
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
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
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reading {
    pub recipe: String,
    pub record: String,
    pub findings: Vec<Finding>,
}

fn write_docs(path: &Path, docs: &[Document]) -> Result<()> {
    let schema = parse_message_type(
        "message documents {
 REQUIRED BINARY id (UTF8);
 REQUIRED BINARY origin (UTF8);
 REQUIRED BINARY custody (UTF8);
 REQUIRED BINARY metadata (UTF8);
 REQUIRED BINARY text (UTF8);
 }",
    )?;
    let file = File::create_new(path)?;
    let mut writer = SerializedFileWriter::new(&file, Arc::new(schema), Default::default())?;
    let mut group = writer.next_row_group()?;
    for k in 0..5 {
        let mut col = group.next_column()?.context("missing column")?;
        let data = docs
            .iter()
            .map(|d| {
                let v = match k {
                    0 => d.id.clone(),
                    1 => d.origin.clone(),
                    2 => serde_json::to_string(&d.custody)?,
                    3 => serde_json::to_string(&d.metadata)?,
                    _ => d.text.clone(),
                };
                Ok(ByteArray::from(v.into_bytes()))
            })
            .collect::<Result<Vec<_>>>()?;
        col.typed::<ByteArrayType>()
            .write_batch(&data, None, None)?;
        col.close()?;
    }
    group.close()?;
    writer.close()?;
    file.sync_all()?;
    Ok(())
}
fn read_docs(bytes: Vec<u8>) -> Result<Vec<Document>> {
    let reader = SerializedFileReader::new(bytes::Bytes::from(bytes))?;
    reader
        .get_row_iter(None)?
        .map(|row| {
            let r = row?;
            ensure!(r.len() == 5, "unexpected document schema");
            Ok(Document {
                id: r.get_string(0)?.clone(),
                origin: r.get_string(1)?.clone(),
                custody: serde_json::from_str(r.get_string(2)?)?,
                metadata: serde_json::from_str(r.get_string(3)?)?,
                text: r.get_string(4)?.clone(),
            })
        })
        .collect()
}
pub(crate) fn seal(
    dir: &Path,
    recipe: &Recipe,
    docs: &[Document],
    graph: &[Option<Reading>],
) -> Result<CorpusRef> {
    seal_with(dir, recipe, docs, graph, None)
}
pub(crate) fn seal_graph(
    dir: &Path,
    recipe: &Recipe,
    docs: &[Document],
    graph: &[Option<Reading>],
    layer: &GraphLayer,
) -> Result<CorpusRef> {
    seal_with(dir, recipe, docs, graph, Some(layer))
}
fn seal_with(
    dir: &Path,
    recipe: &Recipe,
    docs: &[Document],
    graph: &[Option<Reading>],
    layer: Option<&GraphLayer>,
) -> Result<CorpusRef> {
    let path = dir.join(FILES[1]);
    write_docs(&path, docs)?;
    atomic(&dir.join(FILES[2]), recipe)?;
    atomic(&dir.join(FILES[3]), &graph)?;
    let graph_digest = match layer {
        Some(layer) => {
            let path = dir.join(GRAPH_FILE);
            atomic(&path, layer)?;
            Some(hash(&fs::read(path)?))
        }
        None => None,
    };
    let manifest = Manifest {
        version: VERSION,
        corpus: recipe.corpus.clone(),
        documents: hash(&fs::read(path)?),
        recipe: digest(recipe),
        reading: digest(&graph),
        index: digest(&Index::derive(graph)),
        embed_space: None,
        graph: graph_digest,
    };
    atomic(&dir.join(FILES[0]), &manifest)?;
    Ok(CorpusRef {
        version: VERSION,
        corpus: recipe.corpus.clone(),
        revision: digest(&manifest),
    })
}
pub(crate) fn load(dir: &Path, at: &CorpusRef, index_path: Option<&Path>) -> Result<Snapshot> {
    let manifest: Manifest = read(&dir.join(FILES[0]))?;
    ensure!(
        at.version == VERSION && manifest.version == VERSION && manifest.embed_space.is_none(),
        "unsupported layout or embedding space"
    );
    ensure!(
        at.corpus == manifest.corpus && digest(&manifest) == at.revision,
        "wrong snapshot"
    );
    let recipe: Recipe = read(&dir.join(FILES[2]))?;
    let graph: Vec<Option<Reading>> = read(&dir.join(FILES[3]))?;
    let graph_layer: Option<GraphLayer> = match &manifest.graph {
        Some(expected) => {
            let path = dir.join(GRAPH_FILE);
            let bytes = fs::read(&path).with_context(|| format!("missing {}", path.display()))?;
            ensure!(hash(&bytes) == *expected, "graph digest mismatch");
            Some(serde_json::from_slice(&bytes)?)
        }
        None => None,
    };
    ensure!(
        recipe.corpus == at.corpus
            && digest(&recipe) == manifest.recipe
            && digest(&graph) == manifest.reading,
        "recipe or reading mismatch"
    );
    let bytes = fs::read(dir.join(FILES[1]))?;
    ensure!(
        hash(&bytes) == manifest.documents,
        "document digest mismatch"
    );
    let docs = read_docs(bytes)?;
    crate::validate(&docs, &recipe)?;
    ensure!(graph.len() == docs.len(), "coverage mismatch");
    let reader_expected = recipe.model_reader.is_some() || !recipe.rules.is_empty();
    for (reading, doc) in graph.iter().zip(&docs) {
        let expected = reader_expected && !recipe.deferred.contains(&doc.id);
        ensure!(
            reading.is_some() == expected,
            "reading presence disagrees with recipe and deferred set for {}",
            doc.id
        );
        if let Some(r) = reading {
            ensure!(
                r.record == digest(doc) && r.recipe == manifest.recipe,
                "stale graph for {}",
                doc.id
            );
            for finding in &r.findings {
                let text = crate::span(doc, finding.start, finding.end)
                    .context("finding outside source")?;
                ensure!(
                    recipe.ontology.fields.contains_key(&finding.fact.field)
                        && !finding.fact.value.is_empty()
                        && text.contains(&finding.fact.value),
                    "invalid finding for {}",
                    doc.id
                );
            }
        }
    }
    let index = match index_path {
        Some(path) => read(path)?,
        None => Index::derive(&graph),
    };
    ensure!(
        digest(&index) == manifest.index,
        "invalid index, rebuild required"
    );
    let (identity, decisions, kinds) = load_state(at, &docs, &recipe, &graph, graph_layer)?;
    Ok(Snapshot {
        at: at.clone(),
        docs,
        recipe,
        graph,
        index,
        identity,
        decisions,
        kinds,
    })
}
pub(crate) fn copy(from: &Path, to: &Path) -> Result<()> {
    for name in FILES {
        let target = to.join(name);
        fs::copy(from.join(name), &target)?;
        File::open(target)?.sync_all()?;
    }
    if from.join(GRAPH_FILE).try_exists()? {
        let target = to.join(GRAPH_FILE);
        fs::copy(from.join(GRAPH_FILE), &target)?;
        File::open(target)?.sync_all()?;
    }
    File::open(to)?.sync_all()?;
    Ok(())
}
