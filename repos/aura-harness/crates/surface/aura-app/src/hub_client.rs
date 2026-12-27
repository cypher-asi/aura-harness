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
//! - Tokens come from a [`TokenSource`] (the device's ZID sign-in) and a
//!   fresh one is sent before the last expires ([`TOKEN_EVERY`]).
//! - Local-only events (a typed password) fail to encode and are dropped,
//!   never sent.
//! - Quitting the UI ends only the link: the hub and its agents go on.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context as _};
use async_trait::async_trait;
use aura_ui::events::{Attachment, AttachmentView, TerminalRequest, TerminalUpdate, UploadOutcome};
use aura_ui::{UiCommand, UiEvent};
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
/// Longest any attach may take, including a reconnect.
const ATTACH_WITHIN: Duration = Duration::from_secs(20);
/// Longest wait between reconnects.
const MAX_BACKOFF: Duration = Duration::from_secs(30);

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Where the client's ZID access tokens come from.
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
    /// Its ZID tokens
    pub tokens: Arc<dyn TokenSource>,
}

/// A session driving the hub `attach` names, its data folder (for the
/// UI's own saves) at `data_dir`.
///
/// # Errors
/// The hub can't be reached in time, or refuses this client.
pub async fn attach(attach: Attach, data_dir: std::path::PathBuf) -> anyhow::Result<UiSession> {
    let attach = Arc::new(attach);
    let (socket, _) = connect(&attach, None).await?;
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

/// The device's ZID sign-in, as a [`TokenSource`].
struct ZidTokens(Arc<aura_auth::AuthManager>);

#[async_trait]
impl TokenSource for ZidTokens {
    async fn token(&self) -> Result<String, String> {
        self.0
            .zid_access_token(60)
            .await
            .map_err(|error| error.to_string())?
            .map(|token| token.to_string())
            .ok_or_else(|| "sign in with ZID first (aura login)".to_string())
    }
}

/// [`attach`] to the hub at `url` as this device's ZID sign-in, driving.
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
    tokio::time::timeout(ATTACH_WITHIN, handshake(attach, last_seq))
        .await
        .context("the hub didn't answer in time")?
}

async fn handshake(attach: &Attach, last_seq: Option<u64>) -> anyhow::Result<(Socket, bool)> {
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

/// Quitting a UI closes its attachment. Older clients can still send Quit
/// over the wire, so the server applies the same rule. A deliberate power
/// stop goes through to the session for its normal graceful shutdown.
pub(crate) fn session_event(event: UiEvent) -> Option<UiEvent> {
    match event {
        UiEvent::Quit => None,
        event => Some(event),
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
                let retry = tokio::select! {
                    () = self.quit.cancelled() => return,
                    result = connect(&self.attach, self.last_seq) => result,
                };
                match retry {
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
                    let Some(event) = event.and_then(session_event) else { return true; };
                    if let Some(why) = refused_on_hub(&event) {
                        self.refuse(event, why).await;
                        continue;
                    }
                    if !send_event(&mut socket, event, &self.to_ui).await { return false; }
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

/// What the chat says when a message's attachments can't go to the hub.
///
/// Files have no size limit on a hub's own computer (the user's
/// decision; see `aura_core_types::attachments`). This is the one place
/// a message is still turned away for what it carries: attaching through
/// a hub elsewhere isn't built yet (a frame of the wire holds 1 MiB, and
/// a file's path names nothing on the hub). It used to be dropped
/// without a word.
const ATTACHMENTS_STAY: &str = "Message not sent: attachments this large can't be sent to a hub \
     on another machine yet. Send it without them, or from the app on the hub's own machine.";

/// The agent whose chat `event` was sent from and what it attached, when
/// it is a message that carries attachments.
fn attached(event: &UiEvent) -> Option<(&str, &[Attachment])> {
    let (UiEvent::UserMessage {
        agent_id,
        attachments,
        ..
    }
    | UiEvent::EditQueued {
        agent_id,
        attachments,
        ..
    }
    | UiEvent::PlanInChannel {
        agent_id,
        attachments,
        ..
    }) = event
    else {
        return None;
    };
    (!attachments.is_empty()).then_some((agent_id.as_str(), attachments.as_slice()))
}

/// What tells the chat that `attachments` of a message from `agent_id`'s
/// chat were not sent: their chips stop showing them as sending.
fn not_sent(agent_id: &str, attachments: &[Attachment]) -> UiCommand {
    let failed = UiCommand::Uploads(UploadOutcome::Failed {
        attachments: (attachments.iter())
            .map(|attachment| AttachmentView {
                preview: None,
                ..AttachmentView::unsent(attachment)
            })
            .collect(),
        reason: ATTACHMENTS_STAY.to_string(),
    });
    if agent_id.is_empty() {
        return failed;
    }
    UiCommand::ForAgent {
        agent_id: agent_id.to_string(),
        command: Box::new(failed),
    }
}

/// Send `event` to the hub. An event that can't be encoded isn't sent:
/// one that stays on this device by design is dropped, and a message
/// whose attachments the wire can't carry says so on `to_ui`. False when
/// the link dropped.
async fn send_event(socket: &mut Socket, event: UiEvent, to_ui: &mpsc::Sender<UiCommand>) -> bool {
    let unsent = attached(&event).map(|(agent_id, attachments)| not_sent(agent_id, attachments));
    match encode(&ClientFrame::Event { event }) {
        Ok(text) => socket.send(Message::Text(text.into())).await.is_ok(),
        Err(error) => {
            if let Some(unsent) = unsent {
                tracing::warn!(%error, "A message's attachments can't cross to the hub; it was not sent");
                let _ = to_ui.send(unsent).await;
                let warning = UiCommand::ShowWarning(ATTACHMENTS_STAY.to_string());
                let _ = to_ui.send(warning).await;
            } else {
                tracing::info!(%error, "An event that stays on this device wasn't sent to the hub");
            }
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_ui::events::{AttachmentData, AttachmentKind};

    #[test]
    fn quitting_a_client_detaches_but_explicit_power_stops_reach_the_session() {
        use aura_ui::events::PowerStop;
        let from_wire = |event| {
            let frame = encode(&ClientFrame::Event { event }).unwrap();
            let ClientFrame::Event { event } = decode(&frame).unwrap() else {
                panic!("expected an event");
            };
            session_event(event)
        };
        assert!(from_wire(UiEvent::Quit).is_none());
        assert!(matches!(
            from_wire(UiEvent::PowerStop(PowerStop::Shutdown)),
            Some(UiEvent::PowerStop(PowerStop::Shutdown))
        ));
        assert!(matches!(
            from_wire(UiEvent::RefreshAgents),
            Some(UiEvent::RefreshAgents)
        ));
    }

    fn message(data: AttachmentData) -> UiEvent {
        UiEvent::UserMessage {
            agent_id: "ab12".into(),
            text: "see [file 1]".into(),
            shown: true,
            attachments: vec![Attachment {
                kind: AttachmentKind::File,
                name: "disk.img".into(),
                media_type: "application/octet-stream".into(),
                data,
                label: 1,
            }],
        }
    }

    #[test]
    fn a_message_whose_attachments_cannot_cross_is_named_as_not_sent() {
        let by_path = message(AttachmentData::File {
            path: "/home/user/disk.img".into(),
            bytes: 300 * 1024 * 1024,
        });
        let (agent_id, attachments) = attached(&by_path).expect("it carries a file");
        let UiCommand::ForAgent { agent_id, command } = not_sent(agent_id, attachments) else {
            panic!("addressed to its chat");
        };
        assert_eq!(agent_id, "ab12");
        let UiCommand::Uploads(UploadOutcome::Failed {
            attachments,
            reason,
        }) = *command
        else {
            panic!("its chips are told it failed");
        };
        assert_eq!(attachments[0].name, "disk.img");
        assert!(reason.starts_with("Message not sent"), "{reason}");
        // Nothing the user reads names the old limit.
        assert!(!ATTACHMENTS_STAY.contains("10 M"));
        // The path makes it fail to encode, which is what sends the above.
        assert!(encode(&ClientFrame::Event { event: by_path }).is_err());
        // Other events, and messages without attachments, say nothing.
        assert!(attached(&UiEvent::Whoami).is_none());
        let mut plain = message(Vec::new().into());
        if let UiEvent::UserMessage { attachments, .. } = &mut plain {
            attachments.clear();
        }
        assert!(attached(&plain).is_none());
    }
}
