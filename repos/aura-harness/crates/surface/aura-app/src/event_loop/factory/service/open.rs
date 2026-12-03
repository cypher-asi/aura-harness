//! Opening a repo's queue: its integrator, through its PRs and its cloud
//! runner when the repo is on GitHub.

use super::super::repos::forge_of;
use super::RepoQueue;
use aura_exec_merge_queue::forge::GhForge;
use aura_exec_merge_queue::{GitIntegrator, Limits, MergeQueue, QueueConfig, RepoPaths};
use std::sync::Arc;
use tracing::info;

/// Open the queue of `repo`, whose `origin` has the key `origin`, with its
/// integrator: through its PRs and its cloud runner when it is on
/// GitHub. Also the forge, for its scan.
pub(super) async fn open_queue(
    repo: RepoPaths,
    origin: Option<String>,
) -> Result<(Arc<RepoQueue>, Option<Arc<GhForge>>), String> {
    // The target as committed on main, so every worktree agrees; the
    // checks come from each entry's target commit, not this folder.
    let target = aura_exec_merge_queue::resolve_target(&repo.top).await;
    let config = QueueConfig::unchecked(&target);
    let mut integrator = GitIntegrator::new(repo.clone(), config.clone());
    let forge = forge_of(&repo.top).await;
    if let Some(forge) = &forge {
        integrator = super::super::repos::on_github(integrator, forge);
    }
    // Each merge commit credits its agent and the user, as local
    // agents' own commits do.
    integrator = integrator.with_credit(Arc::new(|code: Option<&str>| {
        crate::integrations::get()?.local_credit(code)
    }));
    // A cloud runner lands a repo on GitHub; any other lands here.
    let runner = match &forge {
        Some(forge) => {
            super::super::runner::RunnerHook::from_env(&repo, Arc::clone(forge) as _).await
        }
        None => None,
    };
    if let Some(runner) = &runner {
        integrator = integrator.with_lease(runner.lease());
    }
    let queue = MergeQueue::open(repo.clone(), Arc::new(integrator), Limits::default())
        .await
        .map_err(|e| e.to_string())?;
    info!(repo = %repo.top.display(), target = %config.target, "Merge queue opened");
    let repo_queue = Arc::new(RepoQueue {
        queue,
        target: config.target,
        runner,
        origin,
    });
    Ok((repo_queue, forge))
}
