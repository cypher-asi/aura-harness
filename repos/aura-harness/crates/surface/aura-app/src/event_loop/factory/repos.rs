//! Where the hub's merge queues are: the channels' repos, their
//! coordinators, and the forge each repo's PRs live on.
//!
//! A repo is known by its common git dir and, across separate clones of
//! it, by its `origin` ([`RepoKey`]): a clone shares its repo's one queue
//! and cloud runner ([`queue_repo`]). Two queues of one repo would each
//! start the runner, and each start hands it a fresh token that knocks
//! out the other's.

use crate::event_loop::subagents::AgentHub;
use aura_core_types::AgentId;
use aura_exec_merge_queue::credentials::GitCredentials;
use aura_exec_merge_queue::forge::{origin_key, Forge, GhForge};
use aura_exec_merge_queue::{GitIntegrator, QueueError, RepoPaths};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::info;

/// The forge the PRs of the repo at `top` live on: GitHub through `gh`
/// (its own sign-in, or `GH_TOKEN`/`GITHUB_TOKEN`) when `origin` is on
/// github.com; `None` lands entries by push. It is also the queue's git
/// login: pushes sign in with the token its `gh` uses.
pub(super) async fn forge_of(top: &Path) -> Option<Arc<GhForge>> {
    let slug = aura_exec_merge_queue::forge::origin_slug(top).await?;
    info!(repo = %slug, "The merge queue lands this repo through its pull requests");
    let forge = GhForge::new(slug).with_token_source(Arc::new(github_token));
    Some(Arc::new(forge))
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

/// A repo as its queue knows it: its common git dir and its `origin`'s
/// key ([`origin_key`]). A folder is on it when it is in the repo, or in
/// a separate clone of it (its own common dir, the same `origin`).
#[derive(Debug, Clone, Copy)]
pub(super) struct RepoKey<'a> {
    /// The common git dir of the repo the queue was opened on
    pub(super) common: &'a Path,
    /// Its `origin`'s key; `None` when it has no `origin`
    pub(super) origin: Option<&'a str>,
}

impl RepoKey<'_> {
    /// Whether `repo` is this repo or a clone of it.
    pub(super) async fn matches(&self, repo: &RepoPaths) -> bool {
        if repo.common == self.common {
            return true;
        }
        match self.origin {
            Some(origin) => origin_key(&repo.top).await.as_deref() == Some(origin),
            None => false,
        }
    }

    /// Whether `folder` is in this repo or a clone of it.
    pub(super) async fn holds(&self, folder: &Path) -> bool {
        match RepoPaths::of(folder).await {
            Ok(repo) => self.matches(&repo).await,
            Err(_) => false,
        }
    }
}

/// The repo whose queue a push from `folder` goes to. A repo has one
/// queue and one cloud runner, however many clones of it the hub's
/// agents push from: when `folder`'s repo is, or is a clone of, a
/// channel project's repo, the queue is that project's (one with a queue
/// file first, then the first by folder); else `folder`'s own.
///
/// # Errors
/// `folder` is in no git repository.
pub(crate) async fn queue_repo(hub: &AgentHub, folder: &Path) -> Result<RepoPaths, QueueError> {
    let own = RepoPaths::of(folder).await?;
    let origin = origin_key(&own.top).await;
    let key = RepoKey {
        common: &own.common,
        origin: origin.as_deref(),
    };
    let mut first = None;
    for project in project_folders(hub).await {
        let Ok(repo) = RepoPaths::of(&project).await else {
            continue;
        };
        if !key.matches(&repo).await {
            continue;
        }
        if has_queue_file(&repo).await {
            return Ok(repo);
        }
        first.get_or_insert(repo);
    }
    Ok(first.unwrap_or(own))
}

/// The channels whose project is on the repo `key` names, or a clone
/// of it.
pub(super) async fn channels_on(hub: &AgentHub, key: RepoKey<'_>) -> Vec<String> {
    let mut found = Vec::new();
    for (channel_id, folder) in channel_folders(hub).await {
        if key.holds(&folder).await {
            found.push(channel_id);
        }
    }
    found
}

/// The coordinators of the channels whose project is on the repo `key`
/// names, or a clone of it.
pub(super) async fn coordinators_on(hub: &AgentHub, key: RepoKey<'_>) -> Vec<AgentId> {
    coordinated_channels_on(hub, key)
        .await
        .into_iter()
        .map(|(coordinator, _)| coordinator)
        .collect()
}

/// [`coordinators_on`], each with the id of the channel it coordinates.
pub(super) async fn coordinated_channels_on(
    hub: &AgentHub,
    key: RepoKey<'_>,
) -> Vec<(AgentId, String)> {
    let summaries = crate::event_loop::channels::channel_summaries(hub)
        .await
        .unwrap_or_default();
    let mut found = Vec::new();
    for channel in summaries {
        let Some(folder) = channel.project.map(|project| project.folder) else {
            continue;
        };
        let on_repo = key.holds(Path::new(&folder)).await;
        if let (true, Ok(id)) = (on_repo, AgentId::from_hex(&channel.coordinator_id)) {
            found.push((id, channel.id));
        }
    }
    found
}
