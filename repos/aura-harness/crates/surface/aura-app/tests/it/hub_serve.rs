//! The hub with no UI (`aura hub serve`): it opens its session, drains
//! what a UI would be sent so no agent waits on one, stops cleanly when
//! told, with its store and key on disk for the next start; and with a
//! door (`--listen`), a desktop attaches over the wire, is replayed what
//! it missed and drives the hub, while a client the doorman refuses, or
//! on another wire version, never gets in.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use async_trait::async_trait;
use aura_app::hub_client::{attach, Attach, TokenSource};
use aura_app::hub_serve::{serve_until, Doorman, Listen, Served, Stop};
use aura_app::session::{SessionOptions, UiSession};
use aura_ui::{UiCommand, UiEvent};
use aura_ui_wire::{decode, encode, ClientFrame, HubFrame, Update, WIRE_PATH};
use futures_util::{SinkExt as _, StreamExt as _};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

/// Its homes and key file in temp folders, as a server's would be.
struct ServerHome {
    _home: TempDir,
    key: TempDir,
}

impl ServerHome {
    /// The one home every test here shares: the variables are the
    /// process's, so tests running at once must agree on them.
    fn shared() -> &'static Self {
        static HOME: std::sync::OnceLock<ServerHome> = std::sync::OnceLock::new();
        HOME.get_or_init(Self::set)
    }

    fn set() -> Self {
        let home = TempDir::new().unwrap();
        let key = TempDir::new().unwrap();
        std::env::set_var("HOME", home.path());
        std::env::set_var(aura_config::env::AURA_HOME, home.path().join(".aura"));
        std::env::set_var("AURA_STATE_KEY_FILE", key.path().join("store.key"));
        std::env::set_var("AURA_DEFAULT_MODEL", "claude-sonnet-4-5");
        Self { _home: home, key }
    }
}

/// Lets in `good` only.
struct OnlyGood;

#[async_trait]
impl Doorman for OnlyGood {
    async fn admit(&self, token: &str) -> Result<(), String> {
        (token == "good")
            .then_some(())
            .ok_or_else(|| "refused".to_string())
    }
}

struct Fixed(&'static str);

#[async_trait]
impl TokenSource for Fixed {
    async fn token(&self) -> Result<String, String> {
        Ok(self.0.to_string())
    }
}

/// A serving hub on `dir`, with a door when `door`.
struct Hub {
    quit: CancellationToken,
    served: Arc<Served>,
    serving: tokio::task::JoinHandle<anyhow::Result<()>>,
}

impl Hub {
    async fn start(dir: &std::path::Path, door: bool) -> Self {
        let options = SessionOptions {
            dir: Some(dir.to_path_buf()),
            provider: "mock".to_string(),
            ..SessionOptions::default()
        };
        let listen = door.then(|| Listen {
            addr: "127.0.0.1:0".parse().unwrap(),
            doorman: Arc::new(OnlyGood),
        });
        let quit = CancellationToken::new();
        let served = Arc::new(Served::default());
        let stop = Stop {
            quit: quit.clone(),
            limit: None,
        };
        let serving = tokio::spawn({
            let served = Arc::clone(&served);
            async move { serve_until(&options, listen, stop, served).await }
        });
        let hub = Self {
            quit,
            served,
            serving,
        };
        hub.until(|served| {
            served.drained.load(Ordering::Relaxed) > 0 && (!door || served.bound.get().is_some())
        })
        .await;
        hub
    }

    async fn until(&self, done: impl Fn(&Served) -> bool) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        while !done(&self.served) {
            assert!(
                !self.serving.is_finished(),
                "the hub ended before it served"
            );
            assert!(
                tokio::time::Instant::now() < deadline,
                "the hub never got there"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    fn url(&self) -> String {
        format!("ws://{}", self.served.bound.get().expect("bound"))
    }

    async fn stop(self) {
        self.quit.cancel();
        tokio::time::timeout(Duration::from_secs(60), self.serving)
            .await
            .expect("the hub stopped in time")
            .expect("joined")
            .expect("stopped cleanly");
    }
}

async fn client(hub: &Hub, token: &'static str, name: &str) -> anyhow::Result<UiSession> {
    let data = TempDir::new().unwrap();
    let attach_to = Attach {
        url: hub.url(),
        client: name.to_string(),
        drive: true,
        tokens: Arc::new(Fixed(token)),
    };
    attach(attach_to, data.path().to_path_buf()).await
}

/// The next command `session` gets that `pick` takes.
async fn next<T>(session: &mut UiSession, mut pick: impl FnMut(&UiCommand) -> Option<T>) -> T {
    loop {
        let command = tokio::time::timeout(Duration::from_secs(60), session.commands.recv())
            .await
            .expect("a command in time")
            .expect("the link is up");
        if let Some(found) = pick(&command) {
            return found;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_hub_with_no_ui_drains_what_a_ui_would_get_and_stops_cleanly() {
    let home = ServerHome::shared();
    let data = TempDir::new().unwrap();
    let hub = Hub::start(data.path(), false).await;
    hub.stop().await;
    assert!(
        home.key.path().join("store.key").exists(),
        "its key is a file"
    );
    assert!(data.path().join("db").is_dir(), "its store is on disk");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_desktop_attaches_is_replayed_the_opening_drives_and_another_takes_over() {
    let _home = ServerHome::shared();
    let data = TempDir::new().unwrap();
    let hub = Hub::start(data.path(), true).await;
    let mut first = client(&hub, "good", "first").await.expect("attached");
    // The opening was sent before it attached: the ring replays it.
    next(&mut first, |c| {
        matches!(c, UiCommand::SetRecords(_)).then_some(())
    })
    .await;
    first.events.send(UiEvent::RefreshAgents).await.unwrap();
    next(&mut first, |c| {
        matches!(c, UiCommand::SetAgents(_)).then_some(())
    })
    .await;
    let _second = client(&hub, "good", "second").await.expect("attached");
    let warning = next(&mut first, |c| match c {
        UiCommand::ShowWarning(text) => Some(text.clone()),
        _ => None,
    })
    .await;
    assert!(warning.contains("another client took over"), "{warning}");
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_sign_in_or_another_wire_version_never_gets_in() {
    let _home = ServerHome::shared();
    let data = TempDir::new().unwrap();
    let hub = Hub::start(data.path(), true).await;
    let refused = client(&hub, "forged", "x").await.err().expect("refused");
    assert!(format!("{refused:#}").contains("refused"), "{refused:#}");
    let url = format!("{}{WIRE_PATH}", hub.url());
    let (mut socket, _) = tokio_tungstenite::connect_async(url.as_str())
        .await
        .unwrap();
    let hello = ClientFrame::Hello {
        wire: 999,
        token: "good".into(),
        client: "future".into(),
        drive: true,
        last_seq: None,
    };
    socket
        .send(tokio_tungstenite::tungstenite::Message::Text(
            encode(&hello).unwrap().into(),
        ))
        .await
        .unwrap();
    let answer = socket.next().await.unwrap().unwrap();
    let frame: HubFrame = decode(answer.to_text().unwrap()).unwrap();
    assert!(
        matches!(
            frame,
            HubFrame::Refused {
                update: Some(Update::Hub),
                ..
            }
        ),
        "{frame:?}"
    );
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn quitting_a_client_leaves_the_same_hub_serving_the_next_client() {
    let _home = ServerHome::shared();
    let data = TempDir::new().unwrap();
    let hub = Hub::start(data.path(), true).await;
    let first = client(&hub, "good", "first").await.unwrap();
    first.events.send(UiEvent::Quit).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), first.events.closed())
        .await
        .expect("the client link ended");
    first.task.finish().await.unwrap();
    let second = client(&hub, "good", "second").await.unwrap();
    let before = hub.served.drained.load(Ordering::Relaxed);
    second.events.send(UiEvent::RefreshAgents).await.unwrap();
    hub.until(|served| served.drained.load(Ordering::Relaxed) > before)
        .await;
    second.task.finish().await.unwrap();
    hub.stop().await;
}
