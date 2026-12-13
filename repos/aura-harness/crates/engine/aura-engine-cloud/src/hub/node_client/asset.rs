//! Direct, bounded asset calls. Never include a response body in a failure:
//! even an upstream error page could echo a private request.

use super::NodeClient;
use crate::CloudResult;
use aura_exec_tools::assets::{Reply, Request};
use std::time::Duration;

/// Authenticated workspace asset endpoint.
pub const ASSET_PATH: &str = "/v1/workspace/asset";
/// Maximum JSON bytes in either direction, including base64 framing.
pub const ASSET_JSON_LIMIT: usize = 1024 * 1024;
/// Inspect and finish can hash the entire multi-GiB file.
pub const ASSET_TIMEOUT: Duration = Duration::from_secs(30 * 60);

impl NodeClient {
    /// Execute one private asset operation on the node's pinned workspace.
    ///
    /// # Errors
    ///
    /// Fails for exec-only nodes, transport errors, refused operations,
    /// oversized messages or invalid replies.
    pub async fn asset(&self, request: Request) -> CloudResult<Reply> {
        const OP: &str = "asset";
        if self.exec.is_some() {
            return Err(self.fail(OP, "assets require direct node HTTP"));
        }
        let body =
            serde_json::to_vec(&request).map_err(|_| self.fail(OP, "invalid asset request"))?;
        if body.len() > ASSET_JSON_LIMIT {
            return Err(self.fail(OP, "asset request exceeds 1 MiB"));
        }
        let body = bytes::Bytes::from(body);
        // Unlike send_through, do not collect or log proxy error bodies.
        let send = |token: aura_config::BoxdToken| {
            self.http
                .post(format!("{}{ASSET_PATH}", self.base))
                .bearer_auth(token.expose())
                .timeout(ASSET_TIMEOUT + Duration::from_secs(30))
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body.clone())
                .send()
        };
        let sent = self.token.current();
        let transport = |_| self.fail(OP, "asset call failed");
        let mut response = send(sent.clone()).await.map_err(transport)?;
        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            if let Some(renewed) = self.token.renewed_from(&sent).await {
                response = send(renewed).await.map_err(transport)?;
            }
        }
        if !response.status().is_success() {
            return Err(self.fail(OP, response.status()));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(transport)? {
            if chunk.len() > ASSET_JSON_LIMIT - bytes.len() {
                return Err(self.fail(OP, "asset reply exceeds 1 MiB"));
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| self.fail(OP, "invalid asset reply"))
    }
}
