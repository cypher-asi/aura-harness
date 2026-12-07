//! Each channel's target branch: the branch its merge queue lands on, its
//! members ship to and start from, and the local git agent keeps the
//! user's checkout on. The user sets it in the channel form ("Target
//! branch", when making a channel or with "Edit channel"). It is kept on
//! the channel's record (`ChannelRecord::target_branch`); empty detects
//! it.
//!
//! ## How a channel's setting reaches the queue
//!
//! The merge queue and the local git worker are per repo (its common git
//! dir), and so are everything else that reads the target: `git_ship` in
//! any worktree, member worktrees, cloud seeding and the runner. They all
//! resolve it with `aura_exec_merge_queue::resolve_target`, whose first
//! source is `aura.target` in the repo's git config. So a channel's
//! setting is applied to its project's repo as `aura.target` ([`apply`]).
//! Precedence is then, as that module documents: the channel's setting,
//! the repo's committed `.aura/merge-queue.toml`, origin's default
//! branch, `main`. The channel's setting wins over the file because it
//! can be set before anything lands.
//!
//! Two channels whose projects are in one repo share its queue, so they
//! share its target: the most recently updated channel with a setting
//! wins, and the other channel's form notes the branch the shared queue
//! lands on. Clearing a channel's setting applies another channel's on
//! the same repo, else unsets `aura.target` so the branch is detected.
//! Outside an edit the hub only writes settings (at startup and on the
//! minute sweep), never unsets, so an `aura.target` set by hand on a repo
//! no channel sets stays.
//!
//! An edit takes effect at once, with no restart: the setting is written,
//! the repo's queue follows it (a queue held on a branch that doesn't
//! exist goes on), its cloud runner gets it, and the local git worker
//! restarts on it ([`handle_edit`]).

use super::subagents::{lock, AgentHub};
use super::LoopState;
use anyhow::bail;
use aura_exec_merge_queue::{describe_target, set_target_setting, RepoPaths, TargetSource};
use aura_ui::events::{ChannelSummary, TargetBranchSource, TargetBranchView};
use aura_ui::UiCommand;
use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// The channels' target branches as last read, by channel id.
#[derive(Default)]
pub(crate) struct ChannelTargets {
    views: Mutex<HashMap<String, TargetBranchView>>,
    refreshing: AtomicBool,
}

impl ChannelTargets {
    /// Give each of `channels` its view.
    pub(crate) fn fill(&self, channels: &mut [ChannelSummary]) {
        let views = lock(&self.views);
        for channel in channels {
            channel.target = views.get(&channel.id).cloned();
        }
    }

    /// Keep `views`; whether they differ from those kept.
    fn replace(&self, views: HashMap<String, TargetBranchView>) -> bool {
        let mut kept = lock(&self.views);
        let changed = *kept != views;
        *kept = views;
        changed
    }
}

/// A target branch typed into the form: trimmed, empty as `None`.
///
/// # Errors
/// It is no plain branch name.
pub(crate) fn checked(branch: Option<String>) -> anyhow::Result<Option<String>> {
    let Some(branch) = branch
        .map(|b| b.trim().to_string())
        .filter(|b| !b.is_empty())
    else {
        return Ok(None);
    };
    if !aura_engine_cloud::workspace::is_branch_name(&branch) {
        bail!("`{branch}` is not a branch name a target can be");
    }
    Ok(Some(branch))
}

/// A channel with a project, as [`apply`] weighs it.
struct Setter {
    common: PathBuf,
    updated_at: DateTime<Utc>,
    target_branch: Option<String>,
}

/// Every channel that is not archived and has a project in a repo.
async fn setters(hub: &AgentHub) -> Vec<Setter> {
    let Some(store) = hub.channels.clone() else {
        return Vec::new();
    };
    let records = tokio::task::spawn_blocking(move || store.list())
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    let mut setters = Vec::new();
    for record in records.into_iter().filter(|record| !record.archived) {
        let folder = record.project_id.as_deref().and_then(|id| {
            let registry = lock(&hub.registry);
            registry.project(id).map(|project| {
                record
                    .working_folder
                    .as_ref()
                    .unwrap_or(&project.folder)
                    .clone()
            })
        });
        let Some(folder) = folder else { continue };
        if let Ok(repo) = RepoPaths::of(&folder).await {
            setters.push(Setter {
                common: repo.common,
                updated_at: record.updated_at,
                target_branch: record.target_branch,
            });
        }
    }
    setters
}

/// The setting the channels on the repo whose common dir is `common`
/// give it: that of the most recently updated one that has one.
fn winner(setters: &[Setter], common: &Path) -> Option<String> {
    setters
        .iter()
        .filter(|setter| setter.common == common && setter.target_branch.is_some())
        .max_by_key(|setter| setter.updated_at)
        .and_then(|setter| setter.target_branch.clone())
}

/// Apply the channels' setting to the repo at `top` and have its queue
/// follow it. With no channel setting one, `aura.target` is unset when
/// `unset`, else left as it is. Returns the target the repo resolves to.
///
/// # Errors
/// `top` is in no repo, or git couldn't write the setting.
pub(crate) async fn apply(hub: &AgentHub, top: &Path, unset: bool) -> anyhow::Result<String> {
    let repo = RepoPaths::of(top).await?;
    let setters = setters(hub).await;
    let wanted = winner(&setters, &repo.common);
    let now = describe_target(&repo.top).await.setting;
    if wanted != now && (wanted.is_some() || unset) {
        set_target_setting(&repo.top, wanted.as_deref()).await?;
        tracing::info!(top = %repo.top.display(), target = ?wanted, "Applied the channels' target branch");
    }
    let followed = super::factory::service::retarget::follow_target(&repo.top).await;
    Ok(match followed {
        Some(target) => target,
        None => aura_exec_merge_queue::resolve_target(&repo.top).await,
    })
}

/// Apply every channel's setting (never unsetting), then read every
/// channel's view again, off the loop; one refresh at a time. At startup
/// and on the minute sweep.
pub(crate) fn refresh(hub: &std::sync::Arc<AgentHub>) {
    let targets = &hub.coordinated.channel_targets;
    if targets.refreshing.swap(true, Ordering::AcqRel) {
        return;
    }
    let hub = std::sync::Arc::clone(hub);
    tokio::spawn(async move {
        let mut tops = HashSet::new();
        for setter in setters(&hub).await {
            if setter.target_branch.is_some() {
                tops.insert(setter.common);
            }
        }
        for common in tops {
            // The common dir of a plain repo is `<top>/.git`.
            let top = common
                .parent()
                .map_or_else(|| common.clone(), Path::to_path_buf);
            if let Err(error) = apply(&hub, &top, false).await {
                tracing::warn!(top = %top.display(), %error, "Could not apply a channel's target branch");
            }
        }
        refresh_views(&hub).await;
        hub.coordinated
            .channel_targets
            .refreshing
            .store(false, Ordering::Release);
    });
}

/// Read every channel's view again; send the lists when one changed.
pub(crate) async fn refresh_views(hub: &AgentHub) {
    let summaries = super::channels::channel_summaries(hub)
        .await
        .unwrap_or_default();
    let mut views = HashMap::new();
    for channel in &summaries {
        let Some(project) = &channel.project else {
            continue;
        };
        let folder = channel
            .working_folder
            .as_deref()
            .unwrap_or_else(|| Path::new(&project.folder));
        if let Some(view) = view_of(folder, channel.target_branch.as_deref()).await {
            views.insert(channel.id.clone(), view);
        }
    }
    if hub.coordinated.channel_targets.replace(views) {
        hub.send_agent_list().await;
    }
}

/// The target of a channel whose project is in `folder` and whose own
/// setting is `own`; `None` when the folder is in no git repository. A
/// repo missing `origin/HEAD` learns it first.
pub(crate) async fn view_of(folder: &Path, own: Option<&str>) -> Option<TargetBranchView> {
    let repo = RepoPaths::of(folder).await.ok()?;
    aura_exec_merge_queue::learn_remote_default(&repo.top).await;
    let resolved = describe_target(&repo.top).await;
    let shared = resolved.source == TargetSource::Setting && own != Some(resolved.branch.as_str());
    let note = if shared {
        Some(format!(
            "another channel on this repo set {}; the repo's one merge queue lands there",
            resolved.branch
        ))
    } else {
        missing_note(&repo.top, &resolved.branch).await
    };
    Some(TargetBranchView {
        branch: resolved.branch,
        source: source_view(resolved.source),
        setting: resolved.setting,
        note,
    })
}

fn source_view(source: TargetSource) -> TargetBranchSource {
    match source {
        TargetSource::Setting => TargetBranchSource::Setting,
        TargetSource::RepoConfig => TargetBranchSource::RepoConfig,
        TargetSource::RemoteDefault => TargetBranchSource::RemoteDefault,
        TargetSource::Fallback => TargetBranchSource::Fallback,
    }
}

/// What to say when the repo at `top` lacks `branch`: on origin when it
/// has one (as last fetched), else locally. An origin with no branch
/// but `aura/` ones is one the merge queue makes `branch` on itself,
/// from the first entry it lands, so nothing needs doing but to wait.
async fn missing_note(top: &Path, branch: &str) -> Option<String> {
    use crate::local_git::git;
    let has_origin = git::ok(top, &["remote", "get-url", "origin"]).await.is_ok();
    let (reference, place) = if has_origin {
        (format!("refs/remotes/origin/{branch}"), "origin")
    } else {
        (format!("refs/heads/{branch}"), "the repository")
    };
    let commit = format!("{reference}^{{commit}}");
    if git::ok(top, &["rev-parse", "--verify", "--quiet", &commit])
        .await
        .is_ok()
    {
        return None;
    }
    if has_origin && !origin_has_own_branch(top).await {
        return Some(format!(
            "origin has no {branch} yet: the merge queue creates it when it lands the first entry"
        ));
    }
    Some(format!(
        "{place} has no branch {branch}: merges wait until it exists or the target changes"
    ))
}

/// Whether origin, as last fetched, has a branch outside `aura/` (its
/// `HEAD` aside): the merge queue makes the target only on an origin
/// without one. Git failing to list them counts as one, so the note
/// then promises nothing.
async fn origin_has_own_branch(top: &Path) -> bool {
    let args = [
        "for-each-ref",
        "--format=%(refname)",
        "refs/remotes/origin/",
    ];
    let Ok(refs) = crate::local_git::git::ok(top, &args).await else {
        return true;
    };
    refs.lines().any(|name| {
        name != "refs/remotes/origin/HEAD" && !name.starts_with("refs/remotes/origin/aura/")
    })
}

/// A channel was made or edited: apply its repo's target (unsetting it
/// when `retargeted` cleared the last setting), have the queue and the
/// local git agent follow, and say where its queue lands when the target
/// was what changed.
pub(crate) async fn handle_edit(state: &LoopState<'_>, channel_id: &str, retargeted: bool) {
    let said = match edited(&state.hub, channel_id, retargeted).await {
        Ok(Some(line)) if retargeted => Some(Ok(line)),
        Ok(_) => None,
        Err(error) => Some(Err(format!(
            "Could not apply the channel's target branch: {error:#}"
        ))),
    };
    if let Some(said) = said {
        let command = UiCommand::Channel(aura_ui::events::ChannelCommand::RepoNotice(said));
        let _ = state.commands.send(command).await;
    }
    super::local_git::refresh(state).await;
}

/// [`handle_edit`]'s work: the line it says, `None` for a channel without
/// a project in a git repository.
pub(crate) async fn edited(
    hub: &AgentHub,
    channel_id: &str,
    retargeted: bool,
) -> anyhow::Result<Option<String>> {
    let summaries = super::channels::channel_summaries(hub).await?;
    let Some(channel) = summaries.iter().find(|channel| channel.id == channel_id) else {
        return Ok(None);
    };
    let Some(project) = &channel.project else {
        return Ok(None);
    };
    let folder = channel
        .working_folder
        .as_deref()
        .unwrap_or_else(|| Path::new(&project.folder));
    let Ok(repo) = RepoPaths::of(folder).await else {
        return Ok(None);
    };
    let target = apply(hub, &repo.top, retargeted).await?;
    refresh_views(hub).await;
    Ok(Some(format!(
        "#{}'s merge queue lands on {target}",
        channel.slug
    )))
}

#[cfg(test)]
mod tests;
