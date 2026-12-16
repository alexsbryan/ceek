// SPDX-License-Identifier: AGPL-3.0-or-later
//! The corpus engine over a data directory, as the host composes it at
//! start: moved from `main.rs` whole, so the bench's driver (`ceek-bench`)
//! composes the engine the served host does.

use std::sync::Arc;

use corpus_index::ingest_port::daemon::IngestPort;
use sovereign_contracts::traits::InferenceProvider;

use crate::state::{serving, LocalInferenceService};

/// The context window the composed provider declares. Ingest reads it as
/// the embed model's (cec-rc1-reach): a chunk longer than it takes is split
/// before it is embedded (`crate::ingest_plugins`).
const PROVIDER_CONTEXT: u32 = 8192;

/// The engine over `dir` and the serving seed, both over one provider at the
/// model service's `/v1` root (`main.rs`'s module note).
pub async fn compose(
    dir: std::path::PathBuf,
    base: &str,
    embed_model: String,
    node_id: &str,
    locus: crate::served::Declared,
) -> Result<(Option<Arc<dyn IngestPort>>, serving::ServingSeed), String> {
    std::fs::create_dir_all(&dir).map_err(|e| format!("data dir {}: {e}", dir.display()))?;
    // The embed space's whole input preparation (the query instruction, the
    // document instruction and the EOS marker) is the CLIENT's here. The
    // model service is an OpenAI-compatible `/v1/embeddings` endpoint, which
    // adds neither, and upstream's daemon that used to is not in this path.
    // An id that names no family is sent as given and said so, never guessed
    // at (AGENTS.md rule 8).
    let embed_family = oicp_types::embed_quirks::EmbedQuirks::for_model_stem(
        embed_model.trim_end_matches(".gguf"),
    );
    let embed_space = embed_family
        .as_ref()
        .map(|(_, quirks)| oicp_types::EmbedModelInfo {
            model_id: embed_model.clone(),
            dimensions: quirks.output_dimensions,
            pooling: quirks.pooling,
            normalization: quirks.normalize,
            query_instruction_prefix: quirks.query_instruction.clone(),
        });
    let mut chat = oicp_client::RemoteApiProvider::new(
        &format!("{base}/v1"),
        None,
        &embed_model,
        PROVIDER_CONTEXT,
    )
    // Upstream's attach-mode provider names its embed model; the sentence
    // scorer refuses one that answers "unknown" (port-diffs.toml, oicp-client).
    .with_embed_model_id(&embed_model);
    match &embed_family {
        Some((family, quirks)) => {
            tracing::info!(
                %embed_model,
                family = *family,
                "ceek-serve: embed inputs prepared here (instruction and EOS)"
            );
            chat = chat.with_input_prep(quirks.clone());
        }
        None => tracing::warn!(
            %embed_model,
            "ceek-serve: embed model matches no known family; inputs are sent as given \
             (no instruction or EOS)"
        ),
    }
    let chat = Arc::new(chat);
    let provider: Arc<dyn InferenceProvider> = Arc::clone(&chat) as Arc<_>;
    let relay = Arc::new(oicp_client::openai_passthrough::OpenAiPassthrough::new(
        Arc::clone(&provider),
        &chat,
    ));
    // Upstream's boot reads the server's manifest once here; a server that
    // does not answer leaves `/oicp/v1/capabilities` on the host's own.
    relay.read_manifest().await;
    let face = corpus_engine::face::compose(corpus_engine::face::IngestParts {
        data_dir: dir.clone(),
        provider,
        embed_model: embed_model.clone(),
        node_id: node_id.to_string(),
        conv_tiered: None,
        folder_tiered: None,
    });
    // cec-rc1-reach: the pdf, epub and docx extractors, and the longest
    // embedding input the provider's declared context takes.
    crate::ingest_plugins::plug(
        &face.engine,
        PROVIDER_CONTEXT,
        embed_family.as_ref().map(|(_, quirks)| quirks),
    );
    // Upstream's daemon spawns the stamp under its supervisor; it is
    // idempotent, so one run at start.
    tokio::spawn((face.lazy_stamp)());
    tracing::info!(data_dir = %dir.display(), %embed_model, "ceek-serve: corpus engine composed");
    Ok((
        Some(face.port),
        serving::ServingSeed {
            local_inference: Some(relay as Arc<dyn LocalInferenceService>),
            embed_model: embed_space,
            locus,
        },
    ))
}
