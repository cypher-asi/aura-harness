//! Opening a repo's queue: its integrator, through its PRs and its cloud
//! runner when the repo is on GitHub, following the repo's target branch
//! as it changes ([`TargetFollower`]).

use super::super::repos::forge_of;
use super::RepoQueue;
use aura_exec_merge_queue::forge::GhForge;
use aura_exec_merge_queue::{
    GitIntegrator, Limits, MergeQueue, QueueConfig, RepoPaths, TargetFollower,
};
use std::sync::Arc;
use tracing::info;

/// A desktop opens only existing journals. Cloud hubs must also discover
/// incumbents in freshly materialized GitHub checkouts.
pub(super) async fn should_open(repo: &RepoPaths, cloud_hub: bool) -> bool {
    super::has_queue_file(repo).await
        || (cloud_hub
            && aura_exec_merge_queue::forge::origin_slug(&repo.top)
                .await
                .is_some())
}

/// Open the queue of `repo`, whose `origin` has the key `origin`, with its
/// integrator: through its PRs and its cloud runner when it is on
/// GitHub. Also the forge, for its scan.
pub(super) async fn open_queue(
    repo: RepoPaths,
    origin: Option<String>,
    cloud_hub: bool,
) -> Result<(Arc<RepoQueue>, Option<Arc<GhForge>>), String> {
    // A repo whose `origin/HEAD` is missing learns its default branch,
    // so a `master` repo merges into `master` with nothing set.
    if !cloud_hub {
        aura_exec_merge_queue::learn_remote_default(&repo.top).await;
    }
    let forge = forge_of(&repo.top).await;
    // A cloud runner lands a repo on GitHub; any other lands here.
    let runner = match &forge {
        Some(forge) => Some(
            super::super::runner::RunnerHook::from_env(&repo, Arc::clone(forge), cloud_hub).await,
        ),
        None if cloud_hub => {
            return Err("A cloud queue needs a GitHub origin and a managed runner.".into());
        }
        None => None,
    };
    // The hook uses the repository slug and signed grant. A cloud
    // follower must not install a desktop forge on its integrator.
    let forge = forge.filter(|_| !cloud_hub);
    let build = {
        let (repo, forge) = (repo.clone(), forge.clone());
        let lease = runner.as_ref().map(|runner| runner.lease());
        // The checks come from each entry's target commit, not this
        // folder; only the target is given here.
        move |target: &str| {
            let mut integrator = GitIntegrator::new(repo.clone(), QueueConfig::unchecked(target));
            if let Some(forge) = &forge {
                integrator = super::super::repos::on_github(integrator, forge);
            }
            // Each merge commit credits its agent and the user, as local
            // agents' own commits do.
            integrator = integrator.with_credit(Arc::new(|code: Option<&str>| {
                crate::integrations::get()?.local_credit(code)
            }));
            match &lease {
                Some(lease) => integrator.with_lease(Arc::clone(lease)),
                None => integrator,
            }
        }
    };
    let follower = Arc::new(TargetFollower::new(repo.top.clone(), build).await);
    let integrator: Arc<dyn aura_exec_merge_queue::Integrator> = follower.clone();
    let queue = if cloud_hub {
        MergeQueue::open_follower(repo, integrator, Limits::default()).await
    } else {
        MergeQueue::open(repo, integrator, Limits::default()).await
    }
    .map_err(|e| e.to_string())?;
    info!(repo = %queue.repo().top.display(), target = %follower.target(), "Merge queue opened");
    let repo_queue = Arc::new(RepoQueue {
        queue,
        follower,
        runner,
        origin,
    });
    Ok((repo_queue, forge))
}

#[cfg(test)]
mod tests;
