//! A new channel's repo set-up on the real event loop: the loop goes on
//! taking events while a clone hangs, and the set-up's end, failed or
//! not, comes back through it.

use super::channel_repo_setup::{channel_exists, create, create_site, setup_slugs};
use super::load::loop_inbox;
use super::support::open_project;
use super::*;
use aura_ui::events::ChannelRepoSetup;
use tokio::net::TcpListener;

/// How long a test waits for what the loop is to send next.
const WITHIN: Duration = Duration::from_secs(60);

/// Read `commands` until one matches `wanted`, failing after [`WITHIN`].
async fn wait_for(
    commands: &mut mpsc::Receiver<UiCommand>,
    what: &str,
    wanted: impl Fn(&UiCommand) -> bool,
) {
    let found = tokio::time::timeout(WITHIN, async {
        while let Some(command) = commands.recv().await {
            if wanted(&command) {
                return true;
            }
        }
        false
    })
    .await;
    assert_eq!(found, Ok(true), "the loop never sent {what}");
}

/// Whether `command` lists channel `#slug`.
fn lists(command: &UiCommand, slug: &str) -> bool {
    matches!(command, UiCommand::SetChannels(list) if list.iter().any(|c| c.slug == slug))
}

/// Whether `command` lists the set-ups under way as `slugs`.
fn setups_are(command: &UiCommand, slugs: &[&str]) -> bool {
    setup_slugs(command).is_some_and(|listed| listed == slugs)
}

#[tokio::test]
async fn the_loop_takes_events_while_a_clone_hangs_and_a_failed_one_makes_no_channel() {
    let (fixture, mut commands) = fixture();
    // A git server that takes the clone's connection and never answers.
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("git://{}/site.git", server.local_addr().unwrap());
    let (events_tx, events_rx) = mpsc::channel::<UiEvent>(8);
    let mut b = borrowed(&fixture);
    let quit = CancellationToken::new();
    let mut inbox = loop_inbox(&fixture, &mut b, events_rx, &quit);
    let mut state = loop_state(&fixture, &mut b);
    let dir = TempDir::new().unwrap();
    let (project_id, folder) = open_project(&fixture.hub, dir.path());
    let hub = &fixture.hub;
    let user = async {
        let repo = ChannelRepoSetup::Existing { url: Some(url) };
        events_tx
            .send(create_site(&project_id, repo))
            .await
            .unwrap();
        wait_for(&mut commands, "#site's set-up", |c| {
            setups_are(c, &["site"])
        })
        .await;
        let (connection, _) = tokio::time::timeout(WITHIN, server.accept())
            .await
            .expect("git connects")
            .unwrap();

        // While git waits on the server, the loop makes another channel.
        let docs = create("docs", None, ChannelRepoSetup::None);
        events_tx.send(docs).await.unwrap();
        wait_for(&mut commands, "#docs listed", |c| lists(c, "docs")).await;
        assert!(!channel_exists(hub, "site"), "made before its repo");

        // The server goes away: the clone fails, and no channel is made.
        drop(connection);
        drop(server);
        wait_for(&mut commands, "the set-up's error", |c| {
            matches!(c, UiCommand::ShowError(text)
                if text.starts_with("Could not set up the channel's repo:"))
        })
        .await;
        wait_for(&mut commands, "no set-ups", |c| setups_are(c, &[])).await;
        quit.cancel();
        drop(events_tx);
    };
    let mut started = startup::Startup::finished();
    tokio::join!(run::run_loop(&mut state, &mut inbox, &mut started), user);
    assert!(!channel_exists(hub, "site"));
    assert!(channel_exists(hub, "docs"));
    assert!(!folder.join(".git").exists());
}

#[tokio::test]
async fn a_set_up_that_works_makes_the_channel_through_the_loop() {
    let (fixture, mut commands) = fixture();
    let (events_tx, events_rx) = mpsc::channel::<UiEvent>(8);
    let mut b = borrowed(&fixture);
    let quit = CancellationToken::new();
    let mut inbox = loop_inbox(&fixture, &mut b, events_rx, &quit);
    let mut state = loop_state(&fixture, &mut b);
    let dir = TempDir::new().unwrap();
    let (project_id, folder) = open_project(&fixture.hub, dir.path());
    let user = async {
        let repo = ChannelRepoSetup::Init { origin: None };
        events_tx
            .send(create_site(&project_id, repo))
            .await
            .unwrap();
        wait_for(&mut commands, "#site listed", |c| lists(c, "site")).await;
        wait_for(&mut commands, "no set-ups", |c| setups_are(c, &[])).await;
        quit.cancel();
        drop(events_tx);
    };
    let mut started = startup::Startup::finished();
    tokio::join!(run::run_loop(&mut state, &mut inbox, &mut started), user);
    assert!(channel_exists(&fixture.hub, "site"));
    assert!(folder.join(".git").exists());
}
