//! Each channel project's repo on GitHub, for INFO's link to it
//! ([`ChannelProjectView::github`]).
//!
//! It is read from the project folder's `origin` remote through git's own
//! files (`git_files`), no git process, on a blocking thread so the event
//! loop never waits on the disk. Only the checked `owner/name` reaches
//! the view: a token inside a remote URL never does. A project with no
//! folder (a missing one), in no repo, or with no `origin` on github.com
//! keeps none.

use super::{git_files, AgentHub, LoopState};
use anyhow::Context;
use aura_engine_cloud::{github::RepoRef, hub::CloudHub};
use aura_ui::events::ChannelSummary;
use std::path::PathBuf;
use tracing::warn;

/// Fill the `github` of each project of `summaries` that has a folder.
pub(crate) async fn fill(hub: &AgentHub, summaries: &mut [ChannelSummary]) {
    let cloud = crate::event_loop::checkpoints::cloud_of(hub);
    fill_with(cloud.as_deref(), summaries).await;
}

async fn fill_with(cloud: Option<&CloudHub>, summaries: &mut [ChannelSummary]) {
    let folders: Vec<(usize, PathBuf)> = summaries
        .iter()
        .enumerate()
        .filter_map(|(at, channel)| {
            let folder = channel.project.as_ref()?.folder.trim();
            (!folder.is_empty()).then(|| (at, PathBuf::from(folder)))
        })
        .collect();
    if folders.is_empty() {
        return;
    }
    let read = tokio::task::spawn_blocking(move || {
        folders
            .into_iter()
            .map(|(at, folder)| (at, git_files::github_repo(&folder)))
            .collect::<Vec<_>>()
    })
    .await;
    let repos = match read {
        Ok(repos) => repos,
        Err(error) => {
            warn!(%error, "Could not read the channel projects' repos");
            return;
        }
    };
    for (at, github) in repos {
        if let Some(project) = summaries.get_mut(at).and_then(|c| c.project.as_mut()) {
            project.github = github;
            if let (Some(cloud), Some(original)) = (
                cloud,
                project.github.as_deref().and_then(RepoRef::from_full_name),
            ) {
                match cloud.project_repository_binding(&original).await {
                    Ok(Some(binding)) => {
                        project.github = Some(binding.canonical.full_name());
                        project.name = binding.canonical.name;
                    }
                    Ok(None) => {}
                    Err(error) => warn!(%error, "Could not read the project's repository binding"),
                }
            }
        }
    }
}

pub(in crate::event_loop) async fn handle_repository_refresh(
    state: &mut LoopState<'_>,
    channel_id: &str,
    candidate: &str,
) {
    match refresh(&state.hub, channel_id, candidate).await {
        Ok(()) => super::send_channels(&state.hub).await,
        Err(error) => {
            super::handlers::show_error(
                state,
                format!("Could not update the repository: {error:#}"),
            )
            .await
        }
    }
}

async fn refresh(hub: &AgentHub, channel_id: &str, candidate: &str) -> anyhow::Result<()> {
    let candidate = RepoRef::from_full_name(candidate).context("expected GitHub owner/name")?;
    let channel = super::open_channel_record(hub, channel_id).await?;
    let id = channel
        .project_id
        .as_deref()
        .context("channel has no project")?;
    let folder = super::check_project(&super::lock(&hub.registry), id)?.to_owned();
    let original = tokio::task::spawn_blocking(move || git_files::github_repo(&folder))
        .await?
        .as_deref()
        .and_then(RepoRef::from_full_name)
        .context("project has no GitHub origin")?;
    let cloud =
        crate::event_loop::checkpoints::cloud_of(hub).context("cloud hub is not connected")?;
    cloud
        .refresh_project_repository(&original, &candidate)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_ui::events::ChannelProjectView;
    use std::fs;

    fn channel(id: &str, folder: Option<&str>) -> ChannelSummary {
        ChannelSummary {
            id: id.into(),
            project: folder.map(|folder| ChannelProjectView {
                id: format!("p-{id}"),
                folder: folder.into(),
                ..ChannelProjectView::default()
            }),
            ..ChannelSummary::default()
        }
    }

    #[tokio::test]
    async fn a_project_in_a_github_checkout_gets_its_repo_and_others_none() {
        let root = tempfile::tempdir().unwrap();
        let git = root.path().join("proj/.git");
        fs::create_dir_all(&git).unwrap();
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(
            git.join("config"),
            "[remote \"origin\"]\n\turl = git@github.com:o/r.git\n",
        )
        .unwrap();
        let proj = root.path().join("proj").display().to_string();
        let bare = root.path().display().to_string();
        let mut summaries = vec![
            channel("a", Some(&proj)),
            channel("b", Some("")),
            channel("c", None),
            channel("d", Some(&bare)),
        ];
        fill_with(None, &mut summaries).await;
        let github: Vec<Option<&str>> = summaries
            .iter()
            .map(|c| c.project.as_ref().and_then(|p| p.github.as_deref()))
            .collect();
        assert_eq!(github, [Some("o/r"), None, None, None]);
        assert!(summaries[2].project.is_none(), "no project stays none");
    }
}
