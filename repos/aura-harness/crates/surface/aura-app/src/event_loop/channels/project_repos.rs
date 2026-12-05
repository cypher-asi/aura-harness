//! Each channel project's repo on GitHub, for INFO's link to it
//! ([`ChannelProjectView::github`]).
//!
//! It is read from the project folder's `origin` remote through git's own
//! files (`git_files`), no git process, on a blocking thread so the event
//! loop never waits on the disk. Only the checked `owner/name` reaches
//! the view: a token inside a remote URL never does. A project with no
//! folder (a missing one), in no repo, or with no `origin` on github.com
//! keeps none.

use super::git_files;
use aura_ui::events::ChannelSummary;
use std::path::PathBuf;
use tracing::warn;

/// Fill the `github` of each project of `summaries` that has a folder.
pub(crate) async fn fill(summaries: &mut [ChannelSummary]) {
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
        }
    }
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
        fill(&mut summaries).await;
        let github: Vec<Option<&str>> = summaries
            .iter()
            .map(|c| c.project.as_ref().and_then(|p| p.github.as_deref()))
            .collect();
        assert_eq!(github, [Some("o/r"), None, None, None]);
        assert!(summaries[2].project.is_none(), "no project stays none");
    }
}
