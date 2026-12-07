//! A runner bound to its repository's GitHub id: the hub starts it only
//! with an id verified for the repository, and says when the runner it
//! links doesn't check every write against that id.
//!
//! ## Why an unbound runner is linked, not held
//!
//! A runner whose build is older than the check (it answers no
//! `repository_id`) keeps landing whatever the hub does: a drain holds it
//! 30 minutes at most, and a runner found running keeps its build. Refusing
//! to link it only blinded the hub: no mirror, no settled runs, provisional
//! ids that clash with the runner's, and a supervisor that could never
//! upgrade it, since only a linked runner's machine is known (2026-12-07,
//! q1389 to q1398). So the hub links it, says so, and its supervisor drains
//! it and recycles it onto the hub's build between entries like any
//! outdated runner (`aura-app` `factory/runner/update.rs`).

use aura_exec_merge_queue::runner::{RunnerApi, RunnerSpec};

use crate::error::{CloudError, CloudResult};
use crate::github::RepoRef;
use crate::repos::{RepoBinding, RepoSync};

/// Start the runner `spec` says on `client`'s node; whether it checks
/// every write against repository `id`. A node of a build from before
/// the check starts it without, and answers `false`: it lands as before
/// until it is upgraded.
///
/// # Errors
///
/// The node refused the start or couldn't be reached, or its runner
/// checks its writes against another repository's ID.
pub(super) async fn start_bound(
    client: &dyn RunnerApi,
    spec: &RunnerSpec,
    id: u64,
) -> CloudResult<bool> {
    let page = client
        .start(spec)
        .await
        .map_err(|e| CloudError::InvalidResponse {
            op: "queue runner start",
            message: e.to_string(),
        })?;
    match page.repository_id {
        Some(answered) if answered == id => Ok(true),
        None => {
            tracing::warn!(
                repository_id = id,
                "The merge queue runner's build doesn't check its repository's ID; it is linked and upgraded onto the hub's build between entries"
            );
            Ok(false)
        }
        Some(answered) => Err(CloudError::InvalidResponse {
            op: "queue runner start",
            message: format!(
                "the runner checks its writes against repository ID {answered}, not this repository's {id}"
            ),
        }),
    }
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use aura_exec_merge_queue::runner::{EnqueueAnswer, EnqueueRequest, RunnerError, RunnerPage};
    use aura_exec_merge_queue::MergeEntry;
    use std::sync::Mutex;
    use std::time::Duration;

    /// A node that answers each start with `repository_id`, and keeps
    /// every drain it is asked for.
    struct Node {
        repository_id: Option<u64>,
        drains: Mutex<Vec<Duration>>,
    }

    impl Node {
        fn answering(repository_id: Option<u64>) -> Self {
            Self {
                repository_id,
                drains: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait::async_trait]
    impl RunnerApi for Node {
        async fn start(&self, _spec: &RunnerSpec) -> Result<RunnerPage, RunnerError> {
            Ok(RunnerPage {
                repository_id: self.repository_id,
                ..RunnerPage::default()
            })
        }
        async fn enqueue(&self, _request: &EnqueueRequest) -> Result<EnqueueAnswer, RunnerError> {
            Err(RunnerError("not here".into()))
        }
        async fn page(&self, _finished: usize) -> Result<RunnerPage, RunnerError> {
            Ok(RunnerPage::default())
        }
        async fn handoff(&self, _entries: Vec<MergeEntry>) -> Result<usize, RunnerError> {
            Ok(0)
        }
        async fn release(&self) -> Result<RunnerPage, RunnerError> {
            Ok(RunnerPage::default())
        }
        async fn drain(&self, hold: Duration) -> Result<bool, RunnerError> {
            self.drains.lock().unwrap().push(hold);
            Ok(false)
        }
    }

    fn spec() -> RunnerSpec {
        let mut spec = crate::queue_runner::runner_spec("aura-queue-1", "o/r");
        spec.repository_id = Some(7);
        spec
    }

    #[tokio::test]
    async fn a_runner_that_echoes_the_id_is_bound() {
        let node = Node::answering(Some(7));
        assert!(start_bound(&node, &spec(), 7).await.unwrap());
        assert!(node.drains.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_runner_from_before_the_check_is_linked_unbound_and_never_held() {
        let node = Node::answering(None);
        assert!(!start_bound(&node, &spec(), 7).await.unwrap());
        assert!(
            node.drains.lock().unwrap().is_empty(),
            "a hold stops nothing the runner lands; it only blinds the hub"
        );
    }

    #[tokio::test]
    async fn a_runner_checking_another_repository_is_refused() {
        let node = Node::answering(Some(8));
        let refused = start_bound(&node, &spec(), 7).await.unwrap_err();
        assert!(refused.to_string().contains("repository ID 8"), "{refused}");
    }
}
