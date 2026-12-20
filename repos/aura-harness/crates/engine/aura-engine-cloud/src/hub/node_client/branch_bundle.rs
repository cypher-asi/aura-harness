//! One of the agent's branches as its node bundles it
//! ([`BRANCH_BUNDLE_PATH`]): how a branch shipped on a machine without
//! `origin` gets to the hub.

use std::time::Duration;

use reqwest::StatusCode;

use super::NodeClient;
use crate::delta::{
    BRANCH_BUNDLE_LIMIT, BRANCH_BUNDLE_PATH, BRANCH_COUNT_HEADER, BRANCH_TIP_HEADER,
};
use crate::workspace::is_object_id;
use crate::CloudResult;
use aura_core_types::ErrorChain;

/// Limit on asking for a branch and reading its bundle.
const BUNDLE_TIMEOUT: Duration = Duration::from_secs(150);

/// What a node without the route answers with: it is older than this
/// hub, and a managed machine's node is only replaced with its machine.
pub const NO_BUNDLE_ROUTE: &str = "the machine's node is older than this app and can't hand a \
     branch to the hub; place the agent on a new machine (its unshipped commits don't move \
     with it, so get them off first)";

/// A branch's commits past what the hub seeded its machine with.
#[derive(Clone, PartialEq, Eq)]
pub struct BranchBundle {
    /// The commit the branch points at.
    pub tip: String,
    /// How many commits the bundle holds.
    pub commits: u64,
    /// The git bundle.
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for BranchBundle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BranchBundle")
            .field("tip", &self.tip)
            .field("commits", &self.commits)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

impl NodeClient {
    /// `branch` of the node's workspace as a bundle of its commits past
    /// what the hub seeded; `None` when it has none.
    ///
    /// # Errors
    ///
    /// When the node can't be asked, lacks the route
    /// ([`NO_BUNDLE_ROUTE`]), refuses the branch, or answers without the
    /// branch's tip or with more than [`BRANCH_BUNDLE_LIMIT`].
    pub async fn branch_bundle(&self, branch: &str) -> CloudResult<Option<BranchBundle>> {
        const OP: &str = "branch bundle";
        if self.exec.is_some() {
            return Err(self.fail(OP, "the node is reached over exec, which reads no bytes"));
        }
        let request = self
            .authed(reqwest::Method::GET, BRANCH_BUNDLE_PATH)
            .query(&[("branch", branch)])
            .timeout(BUNDLE_TIMEOUT);
        let mut response = self.send_through(OP, request).await?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::NO_CONTENT => return Ok(None),
            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => {
                return Err(self.fail(OP, NO_BUNDLE_ROUTE))
            }
            _ => return Err(self.response_failure(OP, response).await),
        }
        let header = |name: &str| {
            let value = response.headers().get(name)?.to_str().ok()?;
            Some(value.to_string())
        };
        let tip = header(BRANCH_TIP_HEADER)
            .filter(|tip| is_object_id(tip))
            .ok_or_else(|| self.fail(OP, "the node did not say which commit it bundled"))?;
        let commits = header(BRANCH_COUNT_HEADER)
            .and_then(|count| count.parse().ok())
            .unwrap_or(0);
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|err| self.fail(OP, ErrorChain(&err)))?
        {
            if (bytes.len() + chunk.len()) as u64 > BRANCH_BUNDLE_LIMIT {
                return Err(self.fail(OP, "the node sent more than a branch bundle may hold"));
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(Some(BranchBundle {
            tip,
            commits,
            bytes,
        }))
    }
}
