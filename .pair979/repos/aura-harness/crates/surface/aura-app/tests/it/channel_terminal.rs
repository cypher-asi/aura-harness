//! A channel's TERMINAL tab, driven through the whole app: a session on
//! temp folders, sent the events the UI sends and read for the commands
//! it gets back.
//!
//! A channel's terminal opens in the channel's project folder, or in
//! `<data_dir>/channels/<slug>` without a project; `cd` carries over to
//! the next line; and when the channel's project changes the terminal
//! moves to the new folder, dropping the `cd` made in the old one.
//!
//! ```text
//! cargo test -p aura-app --test it channel_terminal::
//! ```

// The shell lines (`pwd`, `cd`) are POSIX.
#![cfg(unix)]
// Integration-test crate: test code may unwrap/expect.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use aura_app::session::{self, SessionOptions, UiSession};
use aura_ui::events::ChannelSummary;
use aura_ui::host::PlacementView;
use aura_ui::{UiCommand, UiEvent};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tempfile::TempDir;

/// Longest the session may take to send any one command the test waits
/// for. A bound for a stuck session, not a pause: nothing sleeps.
const STEP: Duration = Duration::from_secs(60);

/// Width of the terminal the lines run in.
const COLS: u16 = 120;

/// The user's home, aura's home and the store's key file, each in a temp
/// folder, so the session writes nothing of the developer's: no run
/// traces in `~/.aura` and no key in the OS keychain.
struct TestHome {
    _home: TempDir,
    _key: TempDir,
}

impl TestHome {
    fn set() -> Self {
        let home = TempDir::new().unwrap();
        let key = TempDir::new().unwrap();
        std::env::set_var("HOME", home.path());
        std::env::set_var(aura_config::env::AURA_HOME, home.path().join(".aura"));
        std::env::set_var("AURA_STATE_KEY_FILE", key.path().join("store.key"));
        // Not Gate, whose pick with no sign-in is a local model the mock
        // provider is never asked for.
        std::env::set_var("AURA_DEFAULT_MODEL", "claude-sonnet-4-5");
        Self {
            _home: home,
            _key: key,
        }
    }
}

/// A running session, driven as its UI would.
struct App {
    session: UiSession,
}

impl App {
    async fn start(data_dir: &Path) -> Self {
        let options = SessionOptions {
            dir: Some(data_dir.to_path_buf()),
            provider: "mock".to_string(),
            ..SessionOptions::default()
        };
        let session = session::start(&options, None).await.expect("session");
        Self { session }
    }

    async fn send(&self, event: UiEvent) {
        self.session
            .events
            .send(event)
            .await
            .expect("session ended");
    }

    /// Read commands until `pick` takes one. An error the session shows
    /// fails the test with its message, rather than a timeout later.
    async fn wait_for<T>(
        &mut self,
        what: &str,
        mut pick: impl FnMut(&UiCommand) -> Option<T>,
    ) -> T {
        loop {
            let command = tokio::time::timeout(STEP, self.session.commands.recv())
                .await
                .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
                .unwrap_or_else(|| panic!("the session ended waiting for {what}"));
            let shown = match &command {
                UiCommand::ForAgent { command, .. } => command.as_ref(),
                other => other,
            };
            if let UiCommand::ShowError(problem) = shown {
                panic!("the session showed an error waiting for {what}: {problem}");
            }
            if let Some(found) = pick(&command) {
                return found;
            }
        }
    }

    /// Open `folder` as a project; its id.
    async fn open_project(&mut self, folder: &Path) -> String {
        self.send(UiEvent::CreateProject {
            folder: folder.to_path_buf(),
            switch: false,
        })
        .await;
        self.wait_for("the project to open", |command| match command {
            UiCommand::ProjectOpened(opened) => Some(opened.project_id.clone()),
            _ => None,
        })
        .await
    }

    /// Make channel `slug` in `project_id` (or none); it as listed.
    async fn create_channel(
        &mut self,
        slug: &str,
        project_id: Option<&str>,
        working_folder: Option<PathBuf>,
    ) -> ChannelSummary {
        self.send(UiEvent::CreateChannel {
            slug: slug.to_string(),
            title: slug.to_string(),
            description: String::new(),
            working_folder,
            project_id: project_id.map(str::to_string),
            placement: PlacementView::Local,
            target_branch: None,
            repo: aura_ui::events::ChannelRepoSetup::None,
        })
        .await;
        self.wait_for("the channel to be listed", |command| {
            listed(command, |channel| channel.slug == slug)
        })
        .await
    }

    /// Run `line` in `agent`'s terminal; what it printed. It must succeed.
    async fn run(&mut self, agent: &str, line: &str) -> String {
        self.send(UiEvent::RunCommand {
            agent_id: agent.to_string(),
            command: line.to_string(),
            cols: COLS,
        })
        .await;
        let (output, exit_code) = self
            .wait_for(&format!("`{line}` to finish"), |command| match command {
                UiCommand::ForAgent { agent_id, command } if agent_id == agent => {
                    match command.as_ref() {
                        UiCommand::CommandFinished { output, exit_code } => {
                            Some((output.clone(), *exit_code))
                        }
                        _ => None,
                    }
                }
                _ => None,
            })
            .await;
        assert_eq!(exit_code, None, "`{line}` failed: {output}");
        output
    }

    /// The folder `agent`'s terminal is in, as `pwd` prints it.
    async fn pwd(&mut self, agent: &str) -> PathBuf {
        let output = self.run(agent, "pwd").await;
        canonical(Path::new(output.trim()))
    }

    /// Wait until `channel`'s coordinator is listed idle: the command
    /// it ran has ended for the event loop too, not only in its chat,
    /// so a project change isn't refused as the coordinator being busy.
    async fn wait_idle(&mut self, channel: &ChannelSummary) {
        let coordinator = channel.coordinator_id.clone();
        self.wait_for("the coordinator to be idle", |command| {
            listed(command, |listed| {
                listed.id == channel.id
                    && listed
                        .members
                        .iter()
                        .any(|member| member.id == coordinator && !member.running)
            })
        })
        .await;
    }

    /// Give `channel` the project `project_id`, as Edit channel does.
    async fn change_project(&mut self, channel: &ChannelSummary, project_id: &str, folder: &Path) {
        self.send(UiEvent::UpdateChannel {
            channel_id: channel.id.clone(),
            slug: channel.slug.clone(),
            title: channel.title.clone(),
            description: channel.description.clone(),
            project_id: Some(project_id.to_string()),
            working_folder: Some(folder.to_owned()),
            placement: channel.placement,
            target_branch: None,
        })
        .await;
        self.wait_for("the channel's new project to be listed", |command| {
            listed(command, |listed| {
                listed.id == channel.id
                    && listed.working_folder.as_deref() == Some(folder)
                    && listed
                        .project
                        .as_ref()
                        .is_some_and(|project| project.id == project_id)
            })
        })
        .await;
    }

    async fn finish(self) {
        let UiSession {
            events,
            commands,
            task,
            ..
        } = self.session;
        drop(events);
        drop(commands);
        task.finish().await.expect("the session to finish");
    }
}

/// The channel of `command`, a channel list, that `wanted` picks.
fn listed(command: &UiCommand, wanted: impl Fn(&ChannelSummary) -> bool) -> Option<ChannelSummary> {
    match command {
        UiCommand::SetChannels(channels) => channels.iter().find(|c| wanted(c)).cloned(),
        _ => None,
    }
}

/// `path` with symlinks resolved, as `pwd` and a temp folder may differ
/// there (`/var` and `/private/var` on macOS).
fn canonical(path: &Path) -> PathBuf {
    path.canonicalize()
        .unwrap_or_else(|e| panic!("{} should exist: {e}", path.display()))
}

/// A channel on project A opens its terminal in A, keeps a `cd`, and
/// moves to B when its project changes to B, the `cd` dropped.
async fn a_project_channel_follows_its_project(app: &mut App, root: &Path) {
    let (a, b) = (root.join("project-a"), root.join("project-b"));
    for folder in [a.join("src/docs"), b.join("src")] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let project_a = app.open_project(&a).await;
    let channel = app
        .create_channel("term-project", Some(&project_a), Some(a.join("src")))
        .await;
    let coordinator = channel.coordinator_id.clone();

    assert_eq!(
        app.pwd(&coordinator).await,
        canonical(&a.join("src")),
        "opens in the selected subfolder"
    );
    app.run(&coordinator, "cd docs").await;
    assert_eq!(
        app.pwd(&coordinator).await,
        canonical(&a.join("src/docs")),
        "`cd` carries over to the next line"
    );

    let project_b = app.open_project(&b).await;
    app.wait_idle(&channel).await;
    app.change_project(&channel, &project_b, &canonical(&b.join("src")))
        .await;
    assert_eq!(
        app.pwd(&coordinator).await,
        canonical(&b.join("src")),
        "moved to B with the `cd` made in A dropped"
    );
}

/// A channel without a project opens its terminal in its channel folder.
async fn a_channel_without_a_project_opens_in_its_folder(app: &mut App, data_dir: &Path) {
    let channel = app.create_channel("term-solo", None, None).await;
    assert_eq!(
        app.pwd(&channel.coordinator_id).await,
        canonical(&data_dir.join("channels").join("term-solo"))
    );
}

/// One session for both, as the factory service and chat notes are the
/// process's: two sessions side by side would share them.
#[test]
fn a_channel_terminal_runs_in_the_channel_folder() {
    let _home = TestHome::set();
    let root = TempDir::new().unwrap();
    let data_dir = root.path().join("aura_data");
    let runtime = aura_app::threads::Budget::of_machine()
        .runtime()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut app = App::start(&data_dir).await;
        a_project_channel_follows_its_project(&mut app, root.path()).await;
        a_channel_without_a_project_opens_in_its_folder(&mut app, &data_dir).await;
        app.finish().await;
    });
    aura_app::threads::stop_runtime(runtime);
}
