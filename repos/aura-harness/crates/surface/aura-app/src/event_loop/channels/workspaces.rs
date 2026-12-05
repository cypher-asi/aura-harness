//! Where each channel member works, for the CHANNELS list's card of
//! active agents: its repo and branch and its folder
//! ([`AgentSummary::workspace`]).
//!
//! A member that runs here is read from its folder in the registry (its
//! own worktree, on its own branch, for a local channel's member) through
//! git's files ([`git_files`]); one placed on a cloud machine from what
//! the cloud hub keeps of it: its branch, its GitHub repo and the
//! project's folder here. Programmed rows (the merge runner, the
//! supervisor) have none.
//!
//! The registry lock is taken only to read the folders, and the file
//! reads run on a blocking thread, never on the event loop.

use super::workspace_git as git_files;
use super::*;
use aura_engine_cloud::hub::PlacedAgent;
use aura_ui::workspace::WorkspaceView;

/// Where a member's workspace is read from.
enum Source {
    /// Its folder on this machine
    Local(PathBuf),
    /// What the cloud hub keeps of it
    Cloud(WorkspaceView),
}

/// Fill the `workspace` of every listed member of `summaries` but the
/// programmed ones. A member with no folder known keeps none.
pub(super) async fn fill(hub: &AgentHub, summaries: &mut [ChannelSummary]) {
    let sources = sources(hub, summaries);
    if sources.is_empty() {
        return;
    }
    let read = tokio::task::spawn_blocking(move || {
        sources
            .into_iter()
            .map(|(id, source)| (id, read(source)))
            .collect::<HashMap<String, WorkspaceView>>()
    })
    .await;
    let mut views = match read {
        Ok(views) => views,
        Err(error) => {
            warn!(%error, "Could not read the channel members' workspaces");
            return;
        }
    };
    for member in summaries.iter_mut().flat_map(|c| c.members.iter_mut()) {
        if let Some(view) = views.remove(&member.id) {
            member.workspace = Some(view);
        }
    }
}

/// The source of each listed member's workspace, by hex id.
fn sources(hub: &AgentHub, summaries: &[ChannelSummary]) -> Vec<(String, Source)> {
    let cloud = crate::event_loop::factory::runner::cloud();
    let registry = lock(&hub.registry);
    summaries
        .iter()
        .flat_map(|channel| &channel.members)
        .filter(|member| member.system.is_none())
        .filter_map(|member| {
            let agent = AgentId::from_hex(&member.id).ok()?;
            let placed = cloud.as_ref().and_then(|cloud| cloud.placed_agent(agent));
            let source = match placed {
                Some(placed) => Source::Cloud(cloud_view(&placed)),
                None => Source::Local(registry.project_folder(agent)?),
            };
            Some((member.id.clone(), source))
        })
        .collect()
}

/// A cloud agent's workspace: its branch, its GitHub repo, and the
/// project's folder on this machine.
fn cloud_view(placed: &PlacedAgent) -> WorkspaceView {
    WorkspaceView {
        repo: placed
            .repo
            .as_ref()
            .map(|repo| format!("{}/{}", repo.owner, repo.name)),
        branch: placed.branch.clone(),
        folder: Some(placed.project_dir.display().to_string()),
    }
}

fn read(source: Source) -> WorkspaceView {
    match source {
        Source::Local(folder) => git_files::local_workspace(&folder),
        Source::Cloud(view) => view,
    }
}
