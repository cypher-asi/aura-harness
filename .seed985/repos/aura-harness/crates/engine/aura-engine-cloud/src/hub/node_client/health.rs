//! A node's `/health` as the hub reads it: which build it runs and when
//! it (and its machine) started (`docs/merge-queue-runner.md` §3). The
//! HOST tab's runner row shows the build.
//!
//! Every field is optional: a node from before a field omits it, and its
//! answer still reads, with that field unknown.

use super::NodeClient;
use crate::hub::node_client::failure_text;
use crate::CloudResult;
use aura_core_types::ErrorChain;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Longest a health read may take: the node answers it at once.
const HEALTH_TIMEOUT: Duration = Duration::from_secs(10);

/// What a node's `/health` says of its build and boot.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeHealth {
    /// The aura version (`0.1.0`)
    #[serde(default)]
    pub version: Option<String>,
    /// The commit its build was made from (12 hex digits)
    #[serde(default)]
    pub git_sha: Option<String>,
    /// The digest of its executable, as the hub compares cloud builds
    #[serde(default)]
    pub build: Option<String>,
    /// When its node process started, RFC 3339 in UTC
    #[serde(default)]
    pub started_at: Option<String>,
    /// Seconds since then
    #[serde(default)]
    pub uptime_secs: Option<u64>,
    /// When its machine booted, RFC 3339 in UTC
    #[serde(default)]
    pub machine_booted_at: Option<String>,
}

impl NodeClient {
    /// The node's `/health`: its build and when it started. Asked once,
    /// with no retries, so a node that doesn't answer costs one timeout.
    ///
    /// # Errors
    ///
    /// The node didn't answer, answered with an error, or not in JSON.
    pub async fn health(&self) -> CloudResult<NodeHealth> {
        let op = "health";
        let request = self
            .http
            .get(format!("{}/health", self.base))
            .timeout(HEALTH_TIMEOUT);
        if let Some(route) = &self.exec {
            return self.read_over_exec(route, op, request).await;
        }
        let response = request
            .send()
            .await
            .map_err(|err| self.fail(op, ErrorChain(&err)))?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(self.fail(op, failure_text(&self.node, status, &body)));
        }
        response
            .json()
            .await
            .map_err(|err| self.fail(op, ErrorChain(&err)))
    }
}

#[cfg(test)]
mod tests;
