//! A client of a hub elsewhere (`docs/aura-in-the-cloud.md` P5): the
//! desktop or terminal UI driving a hub (`aura hub serve --listen`, or the
//! cloud hub) over `aura-ui-wire`, with the same [`UiSession`] a local
//! session has, so the UI doesn't know the difference.
//!
//! ## Invariants
//!
//! - The first attach fails loudly (wrong version, refused sign-in, hub
//!   unreachable); after that a dropped link is retried with backoff,
//!   from the last command seen, and the UI is told while it is down.
//! - Tokens come from a [`TokenSource`] (the device's zID sign-in) and a
//!   fresh one is sent before the last expires ([`TOKEN_EVERY`]).
//! - Local-only events (a typed password) fail to encode and are dropped,
//!   never sent.
//! - Quitting the UI ends only the link: the hub and its agents go on.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context as _};
use async_trait::async_trait;
use aura_ui::{UiCommand, UiEvent};
use aura_ui::events::{TerminalRequest, TerminalUpdate};
use aura_ui_wire::{
    decode, encode, refused_on_hub, ClientFrame, HubFrame, WIRE_PATH, WIRE_VERSION,
};
use futures_util::{SinkExt as _, StreamExt as _};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

use crate::session::{SessionTask, UiSession, UI_COMMANDS};

/// How often a fresh token is sent: well inside zauth's 15 minutes.
pub const TOKEN_EVERY: Duration = Duration::from_secs(10 * 60);
/// Longest the first attach may take.
const ATTACH_WITHIN: Duration = Duration::from_secs(20);
/// Longest wait between reconnects.
const MAX_BACKOFF: Duration = Duration::from_secs(30);

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Where the client's zID access tokens come from.
#[async_trait]
pub trait TokenSource: Send + Sync {
    /// A token with time left on it.
    async fn token(&self) -> Result<String, String>;
}

/// What to attach to, and as whom.
pub struct Attach {
    /// The hub, `ws://host:port` or `wss://host` (boxd's domain)
    pub url: String,
    /// This client's name, as the hub logs it
    pub client: String,
    /// Whether it drives (sends events)
    pub drive: bool,
    /// Its zID tokens
    pub tokens: Arc<dyn TokenSource>,
}

/// A session driving the hub `attach` names, its data folder (for the
/// UI's own saves) at `data_dir`.
///
/// # Errors
/// The hub can't be reached in time, or refuses this client.
pub async fn attach(attach: Attach, data_dir: std::path::PathBuf) -> anyhow::Result<UiSession> {
    let attach = Arc::new(attach);
    let (socket, _) = tokio::time::timeout(ATTACH_WITHIN, connect(&attach, None))
        .await
        .context("the hub didn't answer in time")??;
    let (to_hub, from_ui) = mpsc::channel(100);
    let (to_ui, commands) = mpsc::channel(UI_COMMANDS);
    let quit = CancellationToken::new();
    let link = Link {
        attach,
        from_ui,
        to_ui,
        quit: quit.clone(),
        last_seq: None,
    };
    let handle = tokio::spawn(link.run(socket));
    Ok(UiSession {
        events: to_hub,
        commands,
        task: SessionTask::remote(quit, handle),
        data_dir,
    })
}

/// The device's zID sign-in, as a [`TokenSource`].
struct ZidTokens(Arc<aura_auth::AuthManager>);

#[async_trait]
impl TokenSource for ZidTokens {
    async fn token(&self) -> Result<String, String> {
        self.0
            .zid_access_token(60)
            .await
            .map_err(|error| error.to_string())?
            .map(|token| token.to_string())
            .ok_or_else(|| "sign in with zID first (aura login)".to_string())
    }
}

/// [`attach`] to the hub at `url` as this device's zID sign-in, driving.
///
/// # Errors
/// No sign-in here, or as [`attach`].
pub async fn attach_signed_in(
    url: &str,
    data_dir: std::path::PathBuf,
) -> anyhow::Result<UiSession> {
    let auth = Arc::new(aura_auth::AuthManager::new().context("loading sign-in state")?);
    let host = hostname();
    let attach_to = Attach {
        url: url.to_string(),
        client: format!("AURA on {host}"),
        drive: true,
        tokens: Arc::new(ZidTokens(auth)),
    };
    attach(attach_to, data_dir).await
}

/// This machine's name, as the phone link names it.
fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_else(|| "this computer".to_string())
}

/// Open the socket, say hello and read the welcome.
async fn connect(attach: &Attach, last_seq: Option<u64>) -> anyhow::Result<(Socket, bool)> {
    let url = format!("{}{WIRE_PATH}", attach.url.trim_end_matches('/'));
    let (mut socket, _) = tokio_tungstenite::connect_async(url.as_str())
        .await
        .with_context(|| format!("connecting to the hub at {}", attach.url))?;
    let token = attach.tokens.token().await.map_err(anyhow::Error::msg)?;
    let hello = ClientFrame::Hello {
        wire: WIRE_VERSION,
        token,
        client: attach.client.clone(),
        drive: attach.drive,
        last_seq,
    };
    socket.send(Message::Text(encode(&hello)?.into())).await?;
    let Some(answer) = socket.next().await else {
        bail!("the hub closed the connection");
    };
    let Message::Text(text) = answer? else {
        bail!("the hub answered with something that isn't a frame");
    };
    match decode::<HubFrame>(&text)? {
        HubFrame::Welcome { driver, .. } => Ok((socket, driver)),
        HubFrame::Refused { reason, .. } => bail!("the hub refused this client: {reason}"),
        _ => bail!("the hub didn't say welcome"),
    }
}

/// The link between the UI's channels and the hub.
struct Link {
    attach: Arc<Attach>,
    from_ui: mpsc::Receiver<UiEvent>,
    to_ui: mpsc::Sender<UiCommand>,
    quit: CancellationToken,
    last_seq: Option<u64>,
}

impl Link {
    /// Carry frames until quit, reconnecting when the link drops.
    async fn run(mut self, first: Socket) {
        let mut socket = Some(first);
        let mut backoff = Duration::from_secs(1);
        while !self.quit.is_cancelled() {
            let Some(open) = socket.take() else {
                tokio::select! {
                    () = self.quit.cancelled() => return,
                    () = tokio::time::sleep(backoff) => {}
                }
                backoff = (backoff * 2).min(MAX_BACKOFF);
                match connect(&self.attach, self.last_seq).await {
                    Ok((open, _)) => {
                        backoff = Duration::from_secs(1);
                        socket = Some(open);
                    }
                    Err(error) => {
                        self.tell(format!("Still can't reach the hub: {error:#}"))
                            .await;
                    }
                }
                continue;
            };
            if self.carry(open).await {
                return;
            }
            self.tell("Lost the link to the hub; reconnecting".to_string())
                .await;
        }
    }

    /// Carry frames on `socket`; true when the UI quit, false when the
    /// link dropped.
    async fn carry(&mut self, mut socket: Socket) -> bool {
        let mut refresh = tokio::time::interval(TOKEN_EVERY);
        refresh.tick().await;
        loop {
            tokio::select! {
                () = self.quit.cancelled() => {
                    let _ = socket.close(None).await;
                    return true;
                }
                frame = socket.next() => {
                    let Some(Ok(Message::Text(text))) = frame else {
                        if matches!(frame, Some(Ok(_))) { continue; }
                        return false;
                    };
                    if !self.take(&text).await { return false; }
                }
                event = self.from_ui.recv() => {
                    let Some(event) = event else { return true; };
                    if let Some(why) = refused_on_hub(&event) {
                        self.refuse(event, why).await;
                        continue;
                    }
                    if !send_event(&mut socket, event).await { return false; }
                }
                _ = refresh.tick() => {
                    if !self.refresh(&mut socket).await { return false; }
                }
            }
        }
    }

    /// Act on a hub frame; false when the link should be dropped.
    async fn take(&mut self, text: &str) -> bool {
        match decode::<HubFrame>(text) {
            Ok(HubFrame::Command { seq, command }) => {
                self.last_seq = Some(seq);
                self.to_ui.send(command).await.is_ok()
            }
            Ok(HubFrame::Detached { reason }) => {
                self.tell(format!("The hub: {reason}")).await;
                true
            }
            Ok(_) => true,
            Err(error) => {
                tracing::warn!(%error, "A frame from the hub didn't read");
                true
            }
        }
    }

    /// Send a fresh token; false when the link should be dropped.
    async fn refresh(&self, socket: &mut Socket) -> bool {
        let Ok(token) = self.attach.tokens.token().await else {
            return true;
        };
        let Ok(text) = encode(&ClientFrame::Token { token }) else {
            return true;
        };
        socket.send(Message::Text(text.into())).await.is_ok()
    }

    /// Answer an event the hub never takes as the UI expects, so nothing
    /// waits on it: a typed command finishes failed, a terminal tab falls
    /// back to lines (which are refused the same way).
    async fn refuse(&self, event: UiEvent, why: &str) {
        let answer = match event {
            UiEvent::RunCommand { .. } => UiCommand::CommandFinished {
                output: format!("{why}\n"),
                exit_code: Some(1),
            },
            UiEvent::Terminal(TerminalRequest::Open { agent_id, .. }) => {
                UiCommand::Terminal(TerminalUpdate::Unavailable { agent_id })
            }
            _ => UiCommand::ShowWarning(why.to_string()),
        };
        let _ = self.to_ui.send(answer).await;
    }

    /// Show `text` in the UI as a warning.
    async fn tell(&self, text: String) {
        let _ = self.to_ui.send(UiCommand::ShowWarning(text)).await;
    }
}

/// Send `event` to the hub; a local-only event is dropped. False when
/// the link dropped.
async fn send_event(socket: &mut Socket, event: UiEvent) -> bool {
    match encode(&ClientFrame::Event { event }) {
        Ok(text) => socket.send(Message::Text(text.into())).await.is_ok(),
        Err(error) => {
            tracing::info!(%error, "An event that stays on this device wasn't sent to the hub");
            true
        }
    }
}
