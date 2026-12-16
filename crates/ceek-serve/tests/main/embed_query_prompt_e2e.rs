// SPDX-License-Identifier: AGPL-3.0-or-later
//! A served text-only query reaches the model service with the embed
//! space's query prompt: the route embeds on the QUERY side, and the client
//! applies the instruction and the EOS marker before the request leaves this
//! process (docs/OPEN_LAYERS.md §12, `embed-query-prompt`).

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use ceek_serve::server::client_router;
use ceek_serve::state::{serving::ServingSeed, AppState};
use kernel_types::NodeId;
use oicp_client::openai_passthrough::OpenAiPassthrough;
use oicp_types::{EmbedModelInfo, EmbedQuirks};
use serde_json::{json, Value};
use sovereign_contracts::traits::InferenceProvider;
use tower::ServiceExt;

use crate::common::fixture_library::{install, library, DIM};

const MODEL: &str = "qwen3-embedding-0.6b";
const QUERY: &str = "river archive ferry";

/// An OpenAI-shaped host that keeps every `/v1/embeddings` input and answers
/// one fixture-dimension vector per input.
async fn recording_host(inputs: Arc<Mutex<Vec<Value>>>) -> String {
    let app = axum::Router::new().route(
        "/v1/embeddings",
        axum::routing::post(move |axum::Json(body): axum::Json<Value>| {
            let inputs = Arc::clone(&inputs);
            async move {
                let input = body["input"].clone();
                let rows = match &input {
                    Value::Array(a) => a.len(),
                    _ => 1,
                };
                inputs.lock().unwrap().push(input);
                let data: Vec<Value> = (0..rows)
                    .map(|i| json!({"embedding": vec![0.0_f32; DIM], "index": i}))
                    .collect();
                axum::Json(json!({"data": data}))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{addr}/v1")
}

async fn search(state: &AppState, body: serde_json::Value) -> (StatusCode, serde_json::Value) {
    let mut req = Request::post("/v1/knowledge/search")
        .header("host", "127.0.0.1:9741")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let addr: SocketAddr = "127.0.0.1:55011".parse().unwrap();
    req.extensions_mut().insert(ConnectInfo(addr));
    let resp = client_router(state.clone()).oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

#[tokio::test]
async fn a_served_query_is_posted_with_the_query_prompt() {
    let lib = library();
    let tmp = tempfile::tempdir().unwrap();
    let indexes = tmp.path().join("indexes");
    std::fs::create_dir_all(&indexes).unwrap();
    install(&indexes, &lib.corpus_id, &lib.documents, true).await;

    let seen = Arc::new(Mutex::new(Vec::new()));
    let url = recording_host(Arc::clone(&seen)).await;
    let quirks = EmbedQuirks::qwen3_embedding();
    let provider = Arc::new(
        oicp_client::RemoteApiProvider::new(&url, None, MODEL, 8192)
            .with_embed_model_id(MODEL)
            .with_input_prep(quirks.clone()),
    );
    let relay = Arc::new(OpenAiPassthrough::new(
        Arc::clone(&provider) as Arc<dyn InferenceProvider>,
        &provider,
    ));
    let embed: corpus_index::types::EmbedFn =
        Arc::new(|_t: &str| Box::pin(async { Ok(vec![0.0_f32; DIM]) }));
    let engine = crate::common::reading_double(indexes, embed);
    let state = AppState::new_with_platform_and_engine_and_serving(
        NodeId::from_u128(1),
        Some(Arc::new(engine)),
        ServingSeed {
            local_inference: Some(relay),
            embed_model: Some(EmbedModelInfo {
                model_id: MODEL.into(),
                dimensions: quirks.output_dimensions,
                pooling: quirks.pooling,
                normalization: quirks.normalize,
                query_instruction_prefix: quirks.query_instruction.clone(),
            }),
            locus: Default::default(),
        },
    );

    let (status, body) = search(
        &state,
        json!({"query_text": QUERY, "corpora": [lib.corpus_id], "limit": 3}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1, "one query embedding: {seen:?}");
    assert_eq!(seen[0], json!(quirks.prepare_query(QUERY)));
    assert!(
        seen[0]
            .as_str()
            .unwrap()
            .starts_with("Instruct: Given a web search query"),
        "the posted query begins with the query prompt: {seen:?}"
    );
}
