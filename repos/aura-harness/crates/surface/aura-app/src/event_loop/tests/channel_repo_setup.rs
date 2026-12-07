//! A new channel whose repo is set up through the UI
//! (`UiEvent::CreateChannel`'s `repo`): a new repo, an existing one
//! cloned into the project's empty folder, and one refused before any
//! channel is made. The set-up runs off the loop: each test sees it
//! listed as under way with no channel yet, then hands its end to the
//! loop's handler as the loop would.

use super::channels_projects::errors;
use super::support::open_project;
use super::*;
use crate::event_loop::channels::{handle_repo_set_up, SetUpDone};
use crate::local_git::tests::git;
use aura_ui::events::{ChannelCommand, ChannelRepoSetup};
use aura_ui::host::PlacementView;
use std::path::Path;

/// How long a test waits for a set-up to end.
const SET_UP_WITHIN: Duration = Duration::from_secs(60);

/// `CreateChannel` for `#slug` in `project_id`, its repo set up as `repo`.
pub(super) fn create(slug: &str, project_id: Option<&str>, repo: ChannelRepoSetup) -> UiEvent {
    UiEvent::CreateChannel {
        slug: slug.to_string(),
        title: slug.to_string(),
        description: String::new(),
        project_id: project_id.map(str::to_string),
        placement: PlacementView::Local,
        working_folder: None,
        target_branch: None,
        repo,
    }
}

/// `CreateChannel` for `#site` in `project_id`, its repo set up as `repo`.
pub(super) fn create_site(project_id: &str, repo: ChannelRepoSetup) -> UiEvent {
    create("site", Some(project_id), repo)
}

/// Whether channel `#slug` exists.
pub(super) fn channel_exists(hub: &AgentHub, slug: &str) -> bool {
    let store = hub.channels.as_ref().unwrap();
    store.by_slug(slug).unwrap().is_some()
}

/// The slugs a `RepoSetups` command lists, if `command` is one.
pub(super) fn setup_slugs(command: &UiCommand) -> Option<Vec<String>> {
    match command {
        UiCommand::Channel(ChannelCommand::RepoSetups(setups)) => {
            Some(setups.iter().map(|setup| setup.slug.clone()).collect())
        }
        _ => None,
    }
}

/// Every `RepoSetups` list in `sent`, in order.
fn setup_lists(sent: &[(Option<String>, UiCommand)]) -> Vec<Vec<String>> {
    sent.iter().filter_map(|(_, c)| setup_slugs(c)).collect()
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

/// Send `event` through the UI handler: `#site`'s repo is listed as
/// being set up and no channel is made yet. Then hand the set-up's end
/// to the loop's handler; returns what that sent.
async fn create_and_finish(
    state: &mut LoopState<'_>,
    commands: &mut mpsc::Receiver<UiCommand>,
    links: &mpsc::Sender<auth::LinkOutcome>,
    event: UiEvent,
) -> Vec<(Option<String>, UiCommand)> {
    let mut ends = state.hub.loop_work.repo_setups.take().unwrap();
    handle_ui_event(state, event, links).await;
    let started = drain(commands);
    assert!(errors(&started).is_empty(), "{started:?}");
    assert_eq!(setup_lists(&started), [["site"]], "{started:?}");
    assert!(!channel_exists(&state.hub, "site"));
    let done: SetUpDone = tokio::time::timeout(SET_UP_WITHIN, ends.recv())
        .await
        .expect("the set-up ends")
        .expect("the desk is open");
    handle_repo_set_up(state, done).await;
    let sent = drain(commands);
    assert_eq!(setup_lists(&sent).last(), Some(&Vec::new()), "{sent:?}");
    sent
}

#[tokio::test]
async fn checkout_probe_reports_worktree_roots_without_setting_up_a_repo() {
    let temp = TempDir::new().unwrap();
    let plain = temp.path().canonicalize().unwrap();
    let repo = plain.join("main");
    let nested = repo.join("src");
    std::fs::create_dir_all(&nested).unwrap();
    git(&repo, &["init", "--quiet"]);
    git(&repo, &["commit", "--allow-empty", "-m", "first"]);
    git(&repo, &["worktree", "add", "--detach", "../linked"]);
    let linked = plain.join("linked");
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    for (folder, expected) in [
        (&plain, None),
        (&repo, Some(&repo)),
        (&nested, Some(&repo)),
        (&linked, Some(&linked)),
    ] {
        let event = UiEvent::ChannelProject(aura_ui::events::ChannelProjectEvent::ProbeCheckout {
            generation: 42,
            folder: folder.clone(),
        });
        handle_ui_event(&mut state, event, &links).await;
        let reply = tokio::time::timeout(SET_UP_WITHIN, commands.recv())
            .await
            .unwrap();
        assert!(
            matches!(reply, Some(UiCommand::Channel(ChannelCommand::CheckoutProbed {
            generation: 42, folder: picked, root,
        })) if picked == *folder && root.as_ref() == expected)
        );
    }
    assert!(!plain.join(".git").exists());
    assert!(!nested.join(".git").exists());
    assert!(git(&repo, &["remote"]).is_empty());
}

#[tokio::test]
async fn detected_repo_keeps_the_nested_project_in_the_channel_store() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let dir = TempDir::new().unwrap();
    git(dir.path(), &["init", "--quiet"]);
    let (parent, root) = open_project(&fixture.hub, dir.path());
    let nested = root.join("src");
    std::fs::create_dir(&nested).unwrap();
    let event = UiEvent::CreateProject {
        folder: nested.clone(),
        switch: false,
    };
    handle_ui_event(&mut state, event, &links).await;
    let project = drain(&mut commands)
        .into_iter()
        .find_map(|(_, command)| match command {
            UiCommand::ProjectOpened(opened) => Some(opened.project_id),
            _ => None,
        })
        .unwrap();
    assert_ne!(project, parent);
    let event = create_site(&project, ChannelRepoSetup::Existing { url: None });
    let sent = create_and_finish(&mut state, &mut commands, &links, event).await;
    assert!(errors(&sent).is_empty(), "{sent:?}");
    let store = fixture.hub.channels.as_ref().unwrap();
    let saved = store.by_slug("site").unwrap().unwrap();
    assert_eq!(saved.project_id.as_ref(), Some(&project));
    let registry = fixture.hub.registry.lock().unwrap();
    assert_eq!(
        registry.project_of(saved.coordinator).unwrap().folder,
        nested
    );
    assert!(!nested.join(".git").exists());
    assert!(git(&root, &["remote"]).is_empty());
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
    let event = create_site(&project_id, repo);
    let sent = create_and_finish(&mut state, &mut commands, &links, event).await;
    assert!(errors(&sent).is_empty(), "{sent:?}");
    assert!(channel_exists(&fixture.hub, "site"));
    assert_eq!(git(&folder, &["rev-parse", "--abbrev-ref", "HEAD"]), "main");
    assert!(
        sent.iter()
            .any(|(_, c)| matches!(c, UiCommand::Channel(ChannelCommand::RepoNotice(Ok(text))) if text.contains("new repo"))),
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
    let event = create_site(&project_id, repo);
    let sent = create_and_finish(&mut state, &mut commands, &links, event).await;
    assert!(errors(&sent).is_empty(), "{sent:?}");
    assert!(channel_exists(&fixture.hub, "site"));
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
    let event = create_site(&project_id, repo);
    let sent = create_and_finish(&mut state, &mut commands, &links, event).await;
    let shown = errors(&sent);
    assert_eq!(shown.len(), 1, "{sent:?}");
    assert!(
        shown[0].starts_with("Could not set up the channel's repo:"),
        "{shown:?}"
    );
    assert!(!channel_exists(&fixture.hub, "site"));
    assert!(!folder.join(".git").exists());
}

#[tokio::test]
async fn a_slug_whose_repo_is_being_set_up_is_refused_until_it_ends() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let dir = TempDir::new().unwrap();
    let (project_id, folder) = open_project(&fixture.hub, dir.path());
    let setups = &fixture.hub.loop_work.repo_setups;
    setups.begin("site", &folder).unwrap();
    handle_ui_event(
        &mut state,
        create("site", None, ChannelRepoSetup::None),
        &links,
    )
    .await;
    let other = dir.path().join("inner");
    std::fs::create_dir_all(&other).unwrap();
    let (inner_id, _) = open_project(&fixture.hub, &other);
    let repo = ChannelRepoSetup::Init { origin: None };
    handle_ui_event(&mut state, create("docs", Some(&inner_id), repo), &links).await;
    let sent = drain(&mut commands);
    let shown = errors(&sent);
    assert_eq!(shown.len(), 2, "{sent:?}");
    assert!(
        shown[0].starts_with("Could not create the channel: #site's repo is being set up"),
        "{shown:?}"
    );
    assert!(
        shown[1].starts_with("Could not set up the channel's repo:")
            && shown[1].contains("#site's repo"),
        "{shown:?}"
    );
    assert!(!channel_exists(&fixture.hub, "site"));
    assert!(!channel_exists(&fixture.hub, "docs"));
    assert!(!other.join(".git").exists());

    setups.end("site");
    let repo = ChannelRepoSetup::Init { origin: None };
    let event = create_site(&project_id, repo);
    let sent = create_and_finish(&mut state, &mut commands, &links, event).await;
    assert!(errors(&sent).is_empty(), "{sent:?}");
    assert!(channel_exists(&fixture.hub, "site"));
}
