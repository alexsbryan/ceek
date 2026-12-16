// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/oicp-client/src/rerank.rs@4b029d3d0
//! The rerank kind's client method: `rerank_batch` over the serving node's
//! `/v1/rerank` route (`sovereign_inference::served_kind::RERANK`).

use sovereign_contracts::error::{Error, Result};
use sovereign_contracts::oicp::openai_types::{RerankRequest, RerankResponse};

use crate::RemoteApiProvider;

impl RemoteApiProvider {
    /// Score `docs` against `query` on the remote's `/rerank` route. Scores
    /// come back in input order whatever order the server lists them in.
    pub(crate) async fn rerank_over_route(&self, query: &str, docs: &[String]) -> Result<Vec<f32>> {
        let admitted = self.outbound(crate::Payload::Texts)?;
        let url = format!("{}/rerank", self.endpoint.resolve().await?);
        let body = RerankRequest {
            model: self.model_id.clone(),
            query: query.to_string(),
            documents: docs.to_vec(),
        };
        let response = self
            .send_honouring_shed(|| admitted.post(&url).json(&body), "Rerank request")
            .await?;
        let parsed: RerankResponse = response
            .json()
            .await
            .map_err(|e| Error::Inference(format!("Failed to parse rerank response: {e}")))?;
        let scores = parsed
            .scores_in_input_order(docs.len())
            .map_err(Error::Inference)?;
        tracing::debug!(target: "oicp_client", docs = docs.len(), "rerank answered over the route");
        Ok(scores)
    }
}
