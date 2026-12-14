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

fn asset_client() -> Result<&'static reqwest::Client, &'static reqwest::Error> {
    // Do not forward private bytes on a 307/308, even without credentials.
    static CLIENT: std::sync::LazyLock<reqwest::Result<reqwest::Client>> =
        std::sync::LazyLock::new(|| {
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()
        });
    CLIENT.as_ref()
}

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
        let mut response = self.send_asset(bytes::Bytes::from(body)).await?;
        let transport = |_| self.fail(OP, "asset reply interrupted");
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

    async fn send_asset(&self, body: bytes::Bytes) -> CloudResult<reqwest::Response> {
        const OP: &str = "asset";
        let http = asset_client().map_err(|_| self.fail(OP, "asset client unavailable"))?;
        // Unlike send_through, do not collect or log proxy error bodies.
        let send = |token: aura_config::BoxdToken| {
            http.post(format!("{}{ASSET_PATH}", self.base))
                .bearer_auth(token.expose())
                .timeout(ASSET_TIMEOUT + Duration::from_secs(30))
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body.clone())
                .send()
        };
        let transport = |_| self.fail(OP, "asset call failed");
        let mut token = self.token.current();
        let mut response = send(token.clone()).await.map_err(transport)?;
        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            if let Some(renewed) = self.token.renewed_from(&token).await {
                token = renewed;
                response = send(token.clone()).await.map_err(transport)?;
            }
        }
        // Fast links can hit the node's shared 30 requests/s governor.
        // Only retry explicit throttling, never an ambiguous write failure.
        for delay in [50, 100, 200, 400, 800] {
            if response.status() != reqwest::StatusCode::TOO_MANY_REQUESTS {
                break;
            }
            tokio::time::sleep(Duration::from_millis(delay)).await;
            response = send(token.clone()).await.map_err(transport)?;
        }
        Ok(response)
    }
}
