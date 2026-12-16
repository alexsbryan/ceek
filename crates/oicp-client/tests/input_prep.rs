// SPDX-License-Identifier: AGPL-3.0-or-later
//! The client's embed input preparation as it reaches the wire: a host that
//! prepares nothing of its own is sent the embed space's instructions and
//! EOS, on the query side and the document side.

use std::sync::{Arc, Mutex};

use oicp_client::RemoteApiProvider;
use serde_json::{json, Value};
use sovereign_contracts::embed_quirks::EmbedQuirks;
use sovereign_contracts::traits::InferenceProvider;

/// An OpenAI-shaped host that keeps every `/v1/embeddings` `input` and
/// answers one one-dimension vector per input.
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
                    .map(|i| json!({"embedding": [0.0], "index": i}))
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

/// The exact strings the model service receives. The query begins with the
/// query prompt and ends with the EOS marker; the document side carries the
/// document instruction (empty for Qwen3-Embedding) and the same EOS. This is
/// the client half of the embed space; a host that prepared inputs itself
/// would need `with_input_prep` left off.
#[tokio::test]
async fn the_posted_query_begins_with_the_query_prompt() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let url = recording_host(Arc::clone(&seen)).await;
    let quirks = EmbedQuirks::qwen3_embedding();
    let provider = RemoteApiProvider::new(&url, None, "qwen3-embedding-0.6b", 8192)
        .with_input_prep(quirks.clone());

    provider.embed_query("who wrote it").await.unwrap();
    provider.embed("a passage").await.unwrap();
    provider
        .embed_batch(&["one".to_string(), "two".to_string()])
        .await
        .unwrap();

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert_eq!(seen[0], json!(quirks.prepare_query("who wrote it")));
    assert!(
        seen[0]
            .as_str()
            .unwrap()
            .starts_with("Instruct: Given a web search query"),
        "the posted query begins with the query prompt: {seen:?}"
    );
    assert_eq!(seen[1], json!(quirks.prepare_document("a passage")));
    assert_eq!(
        seen[2],
        json!([
            quirks.prepare_document("one"),
            quirks.prepare_document("two")
        ])
    );
}

/// Without `with_input_prep` the client sends the text as given: the switch
/// is the whole difference, so a host that does prepare server-side can keep
/// its own arrangement.
#[tokio::test]
async fn a_provider_without_input_prep_posts_the_text_as_given() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let url = recording_host(Arc::clone(&seen)).await;
    let provider = RemoteApiProvider::new(&url, None, "host-prepared", 8192);

    provider.embed_query("who wrote it").await.unwrap();
    provider.embed("a passage").await.unwrap();

    let seen = seen.lock().unwrap();
    assert_eq!(seen[0], json!("who wrote it"));
    assert_eq!(seen[1], json!("a passage"));
}
