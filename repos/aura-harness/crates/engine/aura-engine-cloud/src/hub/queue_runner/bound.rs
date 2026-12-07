//! A runner bound to its repository's GitHub id: the hub starts it only
//! with an id verified for the repository, and only one that says it
//! checks every write against that id is left running.

use std::time::Duration;

use aura_exec_merge_queue::runner::{RunnerApi, RunnerSpec};

use crate::error::{CloudError, CloudResult};
use crate::github::RepoRef;
use crate::hub::node_client::NodeClient;
use crate::repos::{RepoBinding, RepoSync};

/// How long a runner that doesn't check its repository is held for.
const UNBOUND_HOLD: Duration = Duration::from_secs(24 * 60 * 60);

/// Start the runner `spec` says on `client`'s node, and make sure it
/// checks every write against repository `id`: a node of a build from
/// before the check starts it without, so it is held at once and the start
/// fails, and the hub keeps the queue until the runner is on its build.
pub(super) async fn start_bound(
    client: &NodeClient,
    spec: &RunnerSpec,
    id: u64,
) -> CloudResult<()> {
    let page = client
        .start(spec)
        .await
        .map_err(|e| CloudError::InvalidResponse {
            op: "queue runner start",
            message: e.to_string(),
        })?;
    if page.repository_id == Some(id) {
        return Ok(());
    }
    if let Err(error) = client.drain(UNBOUND_HOLD).await {
        tracing::warn!(%error, "Could not hold a merge queue runner that doesn't check its repository");
    }
    Err(CloudError::InvalidResponse {
        op: "queue runner start",
        message: "the runner's build doesn't check its repository's ID; it is held until it runs the hub's".into(),
    })
}

/// `repo`'s verified binding: none means its id was never verified, and no
/// runner is started for it.
pub(super) async fn required_binding(repos: &RepoSync, repo: &RepoRef) -> CloudResult<RepoBinding> {
    repos
        .binding(repo)
        .await?
        .ok_or_else(|| CloudError::InvalidResponse {
            op: "queue repository identity",
            message: "no verified repository ID; confirm the repository in Info → Project".into(),
        })
}
