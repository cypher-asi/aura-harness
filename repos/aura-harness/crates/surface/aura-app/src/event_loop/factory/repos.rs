//! Where the hub's merge queues are: the channels' repos, their
//! coordinators, and the forge each repo's PRs live on.

use crate::event_loop::subagents::AgentHub;
use aura_core_types::AgentId;
use aura_exec_merge_queue::credentials::GitCredentials;
use aura_exec_merge_queue::forge::{origin_slug, Forge, GhForge, RepoSlug};
use aura_exec_merge_queue::{GitIntegrator, RepoPaths};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::info;

/// The forge the PRs of the GitHub repo `slug` (its `origin`'s) live on:
/// GitHub through `gh` (its own sign-in, or `GH_TOKEN`/`GITHUB_TOKEN`).
/// A repo not on github.com has none and lands entries by push. It is
/// also the queue's git login: pushes sign in with the token its `gh`
/// uses.
pub(super) fn forge_of(slug: &RepoSlug) -> Arc<GhForge> {
    info!(repo = %slug, "The merge queue lands this repo through its pull requests");
    let forge = GhForge::new(slug.clone()).with_token_source(Arc::new(github_token));
    Arc::new(forge)
}

/// The repo of a channel's project that `repo` is a separate clone of: a
/// different common git dir whose `origin` is the same GitHub repo.
/// `None` when `repo` is a project's repo itself, or no project's repo
/// is on its GitHub repo.
pub(crate) async fn project_clone_of(hub: &AgentHub, repo: &RepoPaths) -> Option<RepoPaths> {
    let slug = origin_slug(&repo.top).await?;
    let mut found = None;
    for folder in project_folders(hub).await {
        let Ok(project) = RepoPaths::of(&folder).await else {
            continue;
        };
        if project.common == repo.common {
            return None;
        }
        if found.is_none() && origin_slug(&project.top).await.as_ref() == Some(&slug) {
            found = Some(project);
        }
    }
    found
}

/// `integrator` landing through `gh`'s PRs, and signing its git in with
/// the token `gh` uses rather than whatever credential helper git finds:
/// one GitHub login for the whole queue.
pub(super) fn on_github(integrator: GitIntegrator, gh: &Arc<GhForge>) -> GitIntegrator {
    integrator
        .with_forge(Arc::clone(gh) as Arc<dyn Forge>)
        .with_git_credentials(Arc::clone(gh) as Arc<dyn GitCredentials>)
}

/// The token the queue's `gh` gets, in the REPO tab's order: none while
/// `GH_TOKEN` or `GITHUB_TOKEN` is set (`gh` reads those itself), else
/// the token stored in the Integrations panel, else none (`gh`'s own
/// sign-in). Read on each call, so a token stored later is used.
fn github_token() -> Option<String> {
    let set = |name| std::env::var(name).is_ok_and(|value: String| !value.trim().is_empty());
    if set("GH_TOKEN") || set("GITHUB_TOKEN") {
        return None;
    }
    crate::integrations::get().and_then(|integrations| integrations.github_token())
}

/// Whether `repo` has a queue file.
pub(super) async fn has_queue_file(repo: &RepoPaths) -> bool {
    let file = repo.queue_dir().join(aura_exec_merge_queue::QUEUE_FILE);
    tokio::fs::try_exists(&file).await.unwrap_or(false)
}

/// The folders of the channels' projects.
pub(super) async fn project_folders(hub: &AgentHub) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = channel_folders(hub)
        .await
        .into_iter()
        .map(|(_, folder)| folder)
        .collect();
    folders.sort();
    folders.dedup();
    folders
}

/// Each channel with a project, and its project's folder.
pub(super) async fn channel_folders(hub: &AgentHub) -> Vec<(String, PathBuf)> {
    let summaries = crate::event_loop::channels::channel_summaries(hub)
        .await
        .unwrap_or_default();
    summaries
        .into_iter()
        .filter_map(|channel| {
            let folder = channel.project?.folder;
            (!folder.is_empty()).then(|| (channel.id, PathBuf::from(folder)))
        })
        .collect()
}

/// The channels whose project is in the repo whose common git dir is
/// `common`.
pub(super) async fn channels_on(hub: &AgentHub, common: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for (channel_id, folder) in channel_folders(hub).await {
        if RepoPaths::of(&folder)
            .await
            .is_ok_and(|repo| repo.common == common)
        {
            found.push(channel_id);
        }
    }
    found
}

/// The coordinators of the channels whose project is in the repo whose
/// common git dir is `common`.
pub(super) async fn coordinators_on(hub: &AgentHub, common: &Path) -> Vec<AgentId> {
    coordinated_channels_on(hub, common)
        .await
        .into_iter()
        .map(|(coordinator, _)| coordinator)
        .collect()
}

/// [`coordinators_on`], each with the id of the channel it coordinates.
pub(super) async fn coordinated_channels_on(
    hub: &AgentHub,
    common: &Path,
) -> Vec<(AgentId, String)> {
    let summaries = crate::event_loop::channels::channel_summaries(hub)
        .await
        .unwrap_or_default();
    let mut found = Vec::new();
    for channel in summaries {
        let Some(folder) = channel.project.map(|project| project.folder) else {
            continue;
        };
        let on_repo = RepoPaths::of(Path::new(&folder))
            .await
            .is_ok_and(|repo| repo.common == common);
        if let (true, Ok(id)) = (on_repo, AgentId::from_hex(&channel.coordinator_id)) {
            found.push((id, channel.id));
        }
    }
    found
}
