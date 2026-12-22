//! Portable packages: explicit export rights, bound identity and
//! inference-free restore.
//!
//! A local v1 package (`Store::pack`) keeps its original manifest. A portable
//! package adds a licence, a custody grant and ordered record numbering to
//! the manifest, plus an optional embedding space and its vectors. All of
//! them are part of the manifest digest and therefore of the corpus
//! reference. Export refuses an unnamed licence or a grant that does not
//! release every document. Staging is private and validated before the
//! package is promoted to its destination.

use crate::layers::{self, PortableSeal};
use crate::retrieval::{
    EmbeddingStamp, Embeddings, Normalization, PassageEmbedding, SearchRequest, SearchResult,
    VectorQuery,
};
use crate::{Snapshot, Store};
use anyhow::{Context, Result, ensure};
use corpus_protocol::{CorpusRef, Custody, Document, Refusal};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

/// The custody classes a package export may release. `Personal` releases
/// both `Public` and `Personal` documents; `Public` releases only `Public`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Grant {
    Public,
    Personal,
}
impl Grant {
    pub fn releases(self, custody: &Custody) -> bool {
        match (self, custody) {
            (Grant::Personal, _) => true,
            (Grant::Public, Custody::Public) => true,
            (Grant::Public, Custody::Personal) => false,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Grant::Public => "Public",
            Grant::Personal => "Personal",
        }
    }
}

fn custody_name(custody: &Custody) -> &'static str {
    match custody {
        Custody::Public => "Public",
        Custody::Personal => "Personal",
    }
}

/// The embedding space a portable package carries, without a revision pin
/// (the package reference is the pin).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmbedSpace {
    pub encoder: String,
    pub normalization: Normalization,
    pub dimension: usize,
}
impl EmbedSpace {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            !self.encoder.trim().is_empty(),
            "embedding encoder identity is missing"
        );
        ensure!(self.dimension > 0, "embedding dimension must be positive");
        Ok(())
    }
    fn stamp(&self, pin: CorpusRef) -> EmbeddingStamp {
        EmbeddingStamp {
            encoder: self.encoder.clone(),
            normalization: self.normalization,
            dimension: self.dimension,
            pin,
        }
    }
}

/// One document's stable record number and record digest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordNumber {
    pub number: usize,
    pub id: String,
    pub record: String,
}

/// Number documents in their canonical ID order, one-based.
pub fn number_records(docs: &[Document]) -> Vec<RecordNumber> {
    docs.iter()
        .enumerate()
        .map(|(index, doc)| RecordNumber {
            number: index + 1,
            id: doc.id.clone(),
            record: layers::digest(doc),
        })
        .collect()
}

/// The stored embedding layer: one space stamp and one vector per passage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmbeddingLayer {
    pub stamp: EmbedSpace,
    pub vectors: Vec<PassageEmbedding>,
}

/// What an export is allowed to publish. The licence must be named and the
/// grant must release every document's custody.
#[derive(Clone, Debug)]
pub struct ExportOptions {
    pub license: String,
    pub grant: Grant,
    pub embeddings: Option<Embeddings>,
}

/// Validate the identity fields shared by export and package load. Absence of
/// all portable fields is the explicit local v1 package. A partial identity,
/// an unnamed licence, an insufficient grant, a renumbered record list or an
/// embedding space without its layer is refused.
pub(crate) fn validate_identity(
    license: Option<&str>,
    grant: Option<Grant>,
    numbering: Option<&[RecordNumber]>,
    docs: &[Document],
    embed_space: Option<&EmbedSpace>,
    embeddings_digest: Option<&str>,
) -> Result<()> {
    let any = license.is_some() || grant.is_some() || numbering.is_some();
    if !any {
        ensure!(
            embed_space.is_none() && embeddings_digest.is_none(),
            "portable package must bind license, grant and record numbering"
        );
        return Ok(());
    }
    let license = license.context("portable package is missing license")?;
    let grant = grant.context("portable package is missing grant")?;
    let numbering = numbering.context("portable package is missing record numbering")?;
    ensure!(!license.trim().is_empty(), "missing license");
    for doc in docs {
        ensure!(
            grant.releases(&doc.custody),
            "grant {} does not release {} with {} custody",
            grant.as_str(),
            doc.id,
            custody_name(&doc.custody)
        );
    }
    let expected = number_records(docs);
    ensure!(
        numbering == expected.as_slice(),
        "record numbering mismatch"
    );
    ensure!(
        embed_space.is_some() == embeddings_digest.is_some(),
        "embedding space and embeddings layer must be present together"
    );
    if let Some(space) = embed_space {
        space.validate()?;
    }
    Ok(())
}

/// Validate explicit embeddings against the snapshot passages without any
/// model call. The query uses the first stored vector (or a unit placeholder
/// when there are none, in which case completeness fails first).
pub(crate) fn validate_embeddings(snapshot: &Snapshot, embeddings: &Embeddings) -> Result<()> {
    let vector = embeddings
        .vectors
        .first()
        .map(|item| item.vector.clone())
        .unwrap_or_else(|| vec![1.0]);
    let request = SearchRequest {
        words: None,
        meaning: Some(VectorQuery {
            stamp: embeddings.stamp.clone(),
            vector,
            min_score: None,
        }),
        embeddings: Some(embeddings.clone()),
        limit: 1,
    };
    snapshot
        .search(&request)
        .map_err(|error| anyhow::anyhow!("invalid embeddings: {error}"))?;
    Ok(())
}

/// Restore a verified embedding layer onto a snapshot, binding its stamp to
/// the package's own revision and revalidating every passage.
pub(crate) fn restore_embeddings(
    snapshot: &mut Snapshot,
    layer: EmbeddingLayer,
    pin: &CorpusRef,
) -> Result<()> {
    layer.stamp.validate()?;
    let embeddings = Embeddings {
        stamp: layer.stamp.stamp(pin.clone()),
        vectors: layer.vectors,
    };
    validate_embeddings(snapshot, &embeddings)?;
    snapshot.embeddings = Some(embeddings);
    Ok(())
}

impl Snapshot {
    /// Embeddings restored from a portable package, stamped with this pin.
    pub fn stored_embeddings(&self) -> Option<&Embeddings> {
        self.embeddings.as_ref()
    }

    /// Search over this snapshot, using its stored portable embeddings when
    /// the request does not supply corpus embeddings. No encoder or model is
    /// called.
    pub fn search_restored(&self, request: &SearchRequest) -> Result<SearchResult, Refusal> {
        if request.embeddings.is_none() && self.embeddings.is_some() {
            let mut restored = request.clone();
            restored.embeddings = self.embeddings.clone();
            self.search(&restored)
        } else {
            self.search(request)
        }
    }
}

impl Store {
    /// Export a pinned revision as a portable package. The manifest binds the
    /// licence, grant, ordered record numbering, readings and optional
    /// embedding space into the new reference. The staged package is
    /// validated before it is promoted to `out`.
    pub fn export(&self, at: &CorpusRef, options: &ExportOptions, out: &Path) -> Result<CorpusRef> {
        let snapshot = self.open(at)?;
        let license = options.license.trim();
        ensure!(!license.is_empty(), "export refused: missing license");
        for doc in snapshot.documents() {
            ensure!(
                options.grant.releases(&doc.custody),
                "export refused: grant {} does not release {} with {} custody",
                options.grant.as_str(),
                doc.id,
                custody_name(&doc.custody)
            );
        }
        let layer = match &options.embeddings {
            Some(embeddings) => {
                validate_embeddings(&snapshot, embeddings)?;
                Some(EmbeddingLayer {
                    stamp: EmbedSpace {
                        encoder: embeddings.stamp.encoder.clone(),
                        normalization: embeddings.stamp.normalization,
                        dimension: embeddings.stamp.dimension,
                    },
                    vectors: embeddings.vectors.clone(),
                })
            }
            None => None,
        };
        let numbering = number_records(snapshot.documents());
        ensure!(
            !out.try_exists()?,
            "package destination {} already exists",
            out.display()
        );
        let parent = match out.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        let stage = tempfile::tempdir_in(parent)?;
        let exported = layers::seal_portable(
            stage.path(),
            snapshot.recipe(),
            snapshot.documents(),
            &snapshot.graph,
            snapshot.graph_layer.as_ref(),
            PortableSeal {
                license,
                grant: options.grant,
                numbering,
                embeddings: layer.as_ref(),
            },
        )?;
        layers::load(stage.path(), &exported, None)?;
        fs::rename(stage.path(), out)?;
        fs::File::open(parent)?.sync_all()?;
        Ok(exported)
    }
}
