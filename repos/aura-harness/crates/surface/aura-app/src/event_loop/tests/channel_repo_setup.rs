//! A new channel whose repo is set up through the UI
//! (`UiEvent::CreateChannel`'s `repo`): a new repo, an existing one
//! cloned into the project's empty folder, and one refused before any
//! channel is made.

use super::channels_projects::errors;
use super::support::open_project;
use super::*;
use crate::local_git::tests::git;
use aura_ui::events::ChannelRepoSetup;
use aura_ui::host::PlacementView;
use std::path::Path;

/// `CreateChannel` for `#site` in `project_id`, its repo set up as `repo`.
fn create_site(project_id: &str, repo: ChannelRepoSetup) -> UiEvent {
    UiEvent::CreateChannel {
        slug: "site".to_string(),
        title: "Website".to_string(),
        description: String::new(),
        project_id: Some(project_id.to_string()),
        placement: PlacementView::Local,
        target_branch: None,
        repo,
    }
}

/// Whether channel `#site` exists.
fn site_exists(fixture: &Fixture) -> bool {
    let store = fixture.hub.channels.as_ref().unwrap();
    store.by_slug("site").unwrap().is_some()
}

/// A bare repo with one commit under `root`; its URL is its path.
fn bare_remote(root: &Path) -> String {
    let work = root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "--quiet"]);
    git(
        &work,
        &["commit", "--quiet", "--allow-empty", "-m", "first"],
    );
    let bare = root.join("remote.git");
    git(root, &["clone", "--quiet", "--bare", "work", "remote.git"]);
    bare.display().to_string()
}

#[tokio::test]
async fn a_new_repo_is_started_in_the_folder_and_the_channel_made() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let dir = TempDir::new().unwrap();
    let (project_id, folder) = open_project(&fixture.hub, dir.path());
    let repo = ChannelRepoSetup::Init { origin: None };
    handle_ui_event(&mut state, create_site(&project_id, repo), &links).await;
    let sent = drain(&mut commands);
    assert!(errors(&sent).is_empty(), "{sent:?}");
    assert!(site_exists(&fixture));
    assert_eq!(git(&folder, &["rev-parse", "--abbrev-ref", "HEAD"]), "main");
    assert!(
        sent.iter()
            .any(|(_, c)| matches!(c, UiCommand::ShowSuccess(text) if text.contains("new repo"))),
        "{sent:?}"
    );
}

#[tokio::test]
async fn an_existing_repo_is_cloned_into_the_empty_folder_and_the_channel_made() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let remotes = TempDir::new().unwrap();
    let url = bare_remote(remotes.path());
    let dir = TempDir::new().unwrap();
    let (project_id, folder) = open_project(&fixture.hub, dir.path());
    let repo = ChannelRepoSetup::Existing {
        url: Some(url.clone()),
    };
    handle_ui_event(&mut state, create_site(&project_id, repo), &links).await;
    let sent = drain(&mut commands);
    assert!(errors(&sent).is_empty(), "{sent:?}");
    assert!(site_exists(&fixture));
    assert_eq!(git(&folder, &["remote", "get-url", "origin"]), url);
}

#[tokio::test]
async fn a_repo_that_cannot_be_set_up_makes_no_channel() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let remotes = TempDir::new().unwrap();
    let url = bare_remote(remotes.path());
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("notes.txt"), "mine").unwrap();
    let (project_id, folder) = open_project(&fixture.hub, dir.path());
    let repo = ChannelRepoSetup::Existing { url: Some(url) };
    handle_ui_event(&mut state, create_site(&project_id, repo), &links).await;
    let sent = drain(&mut commands);
    let shown = errors(&sent);
    assert_eq!(shown.len(), 1, "{sent:?}");
    assert!(
        shown[0].starts_with("Could not set up the channel's repo:"),
        "{shown:?}"
    );
    assert!(!site_exists(&fixture));
    assert!(!folder.join(".git").exists());
}
