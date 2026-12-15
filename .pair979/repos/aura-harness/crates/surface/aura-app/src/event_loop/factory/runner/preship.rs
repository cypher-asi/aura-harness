//! `git_ship`'s pre-ship check on the merge runner: the hook that hands
//! it to the runner linked for the shipping workspace's repo, so the
//! check runs in the cloud and only falls back to this computer when no
//! runner answers.

use super::host;
use async_trait::async_trait;
use aura_exec_merge_queue::runner::{PreshipAsk, PreshipRequest};
use aura_exec_merge_queue::RepoPaths;
use aura_exec_tools::git_tool::PreshipHook;
use std::path::Path;
use std::time::Duration;

/// Runs pre-ship checks on the repo's linked merge runner.
pub(crate) struct RunnerPreship;

#[async_trait]
impl PreshipHook for RunnerPreship {
    async fn check(
        &self,
        workspace: &Path,
        request: &PreshipRequest,
        _limit: Duration,
    ) -> PreshipAsk {
        let repo = match RepoPaths::of(workspace).await {
            Ok(repo) => repo,
            Err(error) => {
                return PreshipAsk::Unavailable(format!("its repo wasn't found ({error})"))
            }
        };
        let key = host::repo_key(&repo);
        let Some(hook) = host::live_hooks().into_iter().find(|hook| hook.key == key) else {
            return PreshipAsk::Unavailable("no merge runner is on for this repo".to_string());
        };
        let Some(link) = hook.link.read().await.clone() else {
            return PreshipAsk::Unavailable("the merge runner is not linked yet".to_string());
        };
        link.preship(request).await
    }
}
