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

/// Info → Project's repository edit: the name the user typed, and the
/// GitHub id they expect, if they gave one (checked, never trusted).
pub(in crate::event_loop) struct RepositoryEdit<'a> {
    /// The channel whose project it is
    pub(in crate::event_loop) channel_id: &'a str,
    /// The repository's name now, `owner/name`
    pub(in crate::event_loop) candidate: &'a str,
    /// The GitHub id expected, compared with what GitHub reports
    pub(in crate::event_loop) repository_id: Option<u64>,
}

/// Verify the edit and give the new name to the project's machines and
/// runner, through the same path as the agents' `refresh_repository`. The
/// channels are sent again on success; nothing changes on failure.
pub(in crate::event_loop) async fn handle_repository_refresh(
    state: &mut LoopState<'_>,
    edit: &RepositoryEdit<'_>,
) {
    match refresh(&state.hub, edit).await {
        Ok(()) => super::send_channels(&state.hub).await,
        Err(error) => {
            super::handlers::show_error(
                state,
                format!("Could not update the repository: {error:#}"),
            )
            .await;
        }
    }
}

async fn refresh(hub: &AgentHub, edit: &RepositoryEdit<'_>) -> anyhow::Result<()> {
    let candidate =
        RepoRef::from_full_name(edit.candidate.trim()).context("expected GitHub owner/name")?;
    let channel = super::open_channel_record(hub, edit.channel_id).await?;
    let id = channel
        .project_id
        .as_deref()
        .context("channel has no project")?;
    let folder = super::check_project(&super::lock(&hub.registry), id)?.to_owned();
    // The project's own origin names the repository, never the edit: the
    // folder and its origin are left as they are.
    let original = tokio::task::spawn_blocking(move || git_files::github_repo(&folder))
        .await?
        .as_deref()
        .and_then(RepoRef::from_full_name)
        .context("project has no GitHub origin")?;
    let cloud =
        crate::event_loop::checkpoints::cloud_of(hub).context("cloud hub is not connected")?;
    cloud
        .refresh_project_repository(&original, &candidate, edit.repository_id)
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

    /// Info → Project after a verified rename: the project shows the
    /// repository's new name and link, its folder stays the real one, and
    /// the folder's own origin is left as it was.
    #[tokio::test]
    async fn a_verified_rename_shows_the_new_name_and_keeps_the_real_folder() {
        use aura_engine_cloud::github::FakeRepoTokens;
        let root = tempfile::tempdir().unwrap();
        let git = root.path().join("z-billing/.git");
        fs::create_dir_all(&git).unwrap();
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        let config = "[remote \"origin\"]\n\turl = https://github.com/cypher-asi/z-billing.git\n";
        fs::write(git.join("config"), config).unwrap();
        let folder = root.path().join("z-billing").display().to_string();
        let store: std::sync::Arc<dyn aura_store_db::Store> = std::sync::Arc::new(
            aura_store_db::RocksStore::open(root.path().join("db"), false).unwrap(),
        );
        let cloud = CloudHub::new(
            aura_config::CloudConfig::defaults(),
            store,
            root.path().join("home"),
            std::sync::Arc::new(aura_engine_cloud::FakeProvider::new()),
            aura_engine_cloud::snapshots::AuraBinary::Installed,
        )
        .unwrap();
        let tokens = std::sync::Arc::new(FakeRepoTokens::new("aura-agents"));
        let old = RepoRef::from_full_name("cypher-asi/z-billing").unwrap();
        let new = RepoRef::from_full_name("cypher-asi/zpay").unwrap();
        tokens.install_id(&old, 1_147_726_526, "ghs_old", u64::MAX);
        tokens.install_id(&new, 1_147_726_526, "ghs_new", u64::MAX);
        tokens.rename(&old, &new);
        cloud.set_repo_tokens(Some(tokens));
        let binding = cloud
            .refresh_project_repository(&old, &new, Some(1_147_726_526))
            .await
            .unwrap();
        assert_eq!(binding.canonical, new);

        let mut summaries = vec![channel("zpay", Some(&folder))];
        fill_with(Some(&cloud), &mut summaries).await;
        let project = summaries[0].project.as_ref().unwrap();
        assert_eq!(project.name, "zpay");
        assert_eq!(project.github.as_deref(), Some("cypher-asi/zpay"));
        assert_eq!(
            project.github_page().as_deref(),
            Some("https://github.com/cypher-asi/zpay")
        );
        assert_eq!(project.folder, folder);
        assert_eq!(fs::read_to_string(git.join("config")).unwrap(), config);
    }
}
