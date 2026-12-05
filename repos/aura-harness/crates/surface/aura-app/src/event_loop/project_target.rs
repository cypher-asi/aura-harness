//! Each project's target branch, as its Project info shows it and the
//! user edits it (`UiEvent::SetProjectTarget`).
//!
//! The branch itself is resolved by the merge queue's crate
//! (`aura_exec_merge_queue::resolve_target`, whose module doc has the
//! precedence): the project's setting is `aura.target` in its repo's own
//! git config, so the queue, `git_ship` in any worktree, member branches
//! and the local git agent all read the same one. Two projects in one
//! repo share it, as they share the queue.
//!
//! - [`ProjectTargets`]: the views as last read, by project folder, which
//!   the projects list carries ([`ProjectTargets::fill`]).
//! - [`refresh`]: read them again, off the loop: at startup, on the
//!   minute sweep and after an edit. The lists go again only when a view
//!   changed.
//! - [`handle_set`]: an edit. The setting is written, the repo's queue
//!   follows at once (a queue held on a branch that doesn't exist goes
//!   on, with no restart), its cloud runner gets the target, and the
//!   local git worker restarts on it.

use super::subagents::{lock, AgentHub};
use super::LoopState;
use aura_exec_merge_queue::{describe_target, set_target_setting, RepoPaths, TargetSource};
use aura_ui::events::{ProjectSummary, ProjectTargetEdit, ProjectTargetSource, ProjectTargetView};
use aura_ui::UiCommand;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The projects' target branches as last read, by folder.
#[derive(Default)]
pub(crate) struct ProjectTargets {
    views: Mutex<HashMap<String, ProjectTargetView>>,
    refreshing: AtomicBool,
}

impl ProjectTargets {
    /// Give each of `projects` its view, by folder.
    pub(crate) fn fill(&self, projects: &mut [ProjectSummary]) {
        let views = lock(&self.views);
        for project in projects {
            project.target = views.get(&project.folder).cloned();
        }
    }

    /// Keep `views`; whether they differ from those kept.
    fn replace(&self, views: HashMap<String, ProjectTargetView>) -> bool {
        let mut kept = lock(&self.views);
        let changed = *kept != views;
        *kept = views;
        changed
    }
}

/// Clears the refresh flag however the refresh ends.
struct Refreshed<'a>(&'a AtomicBool);

impl Drop for Refreshed<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Read every listed project's target again, off the loop; one refresh
/// at a time.
pub(crate) fn refresh(hub: &Arc<AgentHub>) {
    if hub
        .coordinated
        .project_targets
        .refreshing
        .swap(true, Ordering::AcqRel)
    {
        return;
    }
    let hub = Arc::clone(hub);
    tokio::spawn(async move {
        let _refreshed = Refreshed(&hub.coordinated.project_targets.refreshing);
        refresh_now(&hub).await;
    });
}

/// Read every listed project's target again; send the lists when a view
/// changed.
pub(crate) async fn refresh_now(hub: &AgentHub) {
    let folders: Vec<PathBuf> = lock(&hub.registry)
        .listed_projects()
        .into_iter()
        .map(|project| project.folder.clone())
        .collect();
    let mut views = HashMap::new();
    for folder in folders {
        if let Some(view) = view_of(&folder).await {
            views.insert(folder.display().to_string(), view);
        }
    }
    if hub.coordinated.project_targets.replace(views) {
        hub.send_agent_list().await;
    }
}

/// The target of the project in `folder`; `None` when it is in no git
/// repository. A repo missing `origin/HEAD` learns it first.
pub(crate) async fn view_of(folder: &Path) -> Option<ProjectTargetView> {
    let repo = RepoPaths::of(folder).await.ok()?;
    aura_exec_merge_queue::learn_remote_default(&repo.top).await;
    let resolved = describe_target(&repo.top).await;
    let note = missing_note(&repo.top, &resolved.branch).await;
    Some(ProjectTargetView {
        branch: resolved.branch,
        source: source_view(resolved.source),
        setting: resolved.setting,
        note,
    })
}

fn source_view(source: TargetSource) -> ProjectTargetSource {
    match source {
        TargetSource::Setting => ProjectTargetSource::Setting,
        TargetSource::RepoConfig => ProjectTargetSource::RepoConfig,
        TargetSource::RemoteDefault => ProjectTargetSource::RemoteDefault,
        TargetSource::Fallback => ProjectTargetSource::Fallback,
    }
}

/// What to say when the repo at `top` lacks `branch`: on origin when it
/// has one (as last fetched), else locally.
async fn missing_note(top: &Path, branch: &str) -> Option<String> {
    use crate::local_git::git;
    let has_origin = git::ok(top, &["remote", "get-url", "origin"]).await.is_ok();
    let (reference, place) = if has_origin {
        (format!("refs/remotes/origin/{branch}"), "origin")
    } else {
        (format!("refs/heads/{branch}"), "the repository")
    };
    let commit = format!("{reference}^{{commit}}");
    let found = git::ok(top, &["rev-parse", "--verify", "--quiet", &commit]).await;
    found.is_err().then(|| {
        format!("{place} has no branch {branch}: merges wait until it exists or the target changes")
    })
}

/// The user set or cleared a project's target branch: write it, have the
/// queue and the local git agent follow it, and say how it went.
pub(crate) async fn handle_set(state: &LoopState<'_>, edit: ProjectTargetEdit) {
    let said = match set(&state.hub, &edit).await {
        Ok(line) => UiCommand::ShowSuccess(line),
        Err(why) => UiCommand::ShowWarning(why),
    };
    let _ = state.commands.send(said).await;
    super::local_git::refresh(state).await;
}

/// [`handle_set`]'s work, up to what it says.
pub(crate) async fn set(hub: &AgentHub, edit: &ProjectTargetEdit) -> Result<String, String> {
    let (name, folder) = {
        let registry = lock(&hub.registry);
        let project = registry
            .project(&edit.project_id)
            .ok_or_else(|| format!("No project {} to set the target branch of", edit.project_id))?;
        (project.name(), project.folder.clone())
    };
    let repo = RepoPaths::of(&folder)
        .await
        .map_err(|_| format!("{name} is in no git repository, so it has no target branch"))?;
    let branch = edit
        .branch
        .as_deref()
        .map(str::trim)
        .filter(|b| !b.is_empty());
    set_target_setting(&repo.top, branch)
        .await
        .map_err(|error| format!("Could not set {name}'s target branch: {error}"))?;
    let followed = super::factory::service::retarget::follow_target(&repo.top).await;
    tracing::info!(project = %name, ?branch, ?followed, "Target branch set");
    refresh_now(hub).await;
    let resolved = describe_target(&repo.top).await;
    Ok(match branch {
        Some(_) => format!("{name}'s merge queue lands on {}", resolved.branch),
        None => format!(
            "{name}'s target branch is detected again: {} ({})",
            resolved.branch,
            source_view(resolved.source).label()
        ),
    })
}

#[cfg(test)]
mod tests;
