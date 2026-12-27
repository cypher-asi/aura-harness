//! The hub's door (`docs/aura-in-the-cloud.md` section 4 and P5): the
//! WebSocket clients attach to, `GET /v1/hub/wire`, speaking
//! `aura-ui-wire`.
//!
//! ## Invariants
//!
//! - Nothing is sent before a client's `Hello` passes: its wire version
//!   first, then its ZID token, which must be the hub owner's
//!   ([`Doorman`]). A client that says nothing within [`HELLO_WITHIN`] is
//!   closed.
//! - One client drives at a time: a new driver takes over, and the old
//!   one is told and stays attached read-only. Only the driver's events
//!   reach the session.
//! - Nothing a client sends starts a process on the hub: an event
//!   [`refused_on_hub`] (a typed command, a live shell) never reaches the
//!   session, checked here as well as on the wire.
//! - A client's token is checked again every [`RECHECK_EVERY`] and on each
//!   refresh; one that no longer passes ends its connection.
//! - At most [`MAX_CLIENTS`] at once.
//! - A client that falls behind the stream is closed rather than slowing
//!   the hub; it reconnects and is replayed from the ring.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use aura_ui::{UiCommand, UiEvent};
use aura_ui_wire::{
    decode, encode, refusal, refused_on_hub, ClientFrame, HubFrame, Missed, Replay, WIRE_VERSION,
};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use parking_lot::Mutex;
use tokio::sync::{broadcast, mpsc, watch};

/// Longest a client may take to say `Hello`.
pub const HELLO_WITHIN: Duration = Duration::from_secs(10);
/// How often an attached client's token is checked again.
pub const RECHECK_EVERY: Duration = Duration::from_secs(60);
/// Most clients attached at once.
pub const MAX_CLIENTS: usize = 4;
/// Frames a client may fall behind before it is closed.
const BACKLOG: usize = 1024;

/// Who may come in: the hub owner's ZID token.
#[async_trait]
pub trait Doorman: Send + Sync {
    /// Ok when `token` is the owner's live sign-in; why not otherwise.
    async fn admit(&self, token: &str) -> Result<(), String>;
}

/// What every connection shares: the stream, the ring, who drives.
pub struct Door {
    replay: Mutex<Replay>,
    stream: broadcast::Sender<(u64, String)>,
    driver: watch::Sender<u64>,
    events: mpsc::Sender<UiEvent>,
    doorman: Arc<dyn Doorman>,
    next_client: AtomicU64,
    clients: AtomicUsize,
}

impl Door {
    /// A door into the session whose events go to `events`, letting in
    /// whom `doorman` admits.
    #[must_use]
    pub fn new(events: mpsc::Sender<UiEvent>, doorman: Arc<dyn Doorman>) -> Arc<Self> {
        Arc::new(Self {
            replay: Mutex::new(Replay::new()),
            stream: broadcast::channel(BACKLOG).0,
            driver: watch::channel(0).0,
            events,
            doorman,
            next_client: AtomicU64::new(1),
            clients: AtomicUsize::new(0),
        })
    }

    /// Keep `command` for clients and send it to the attached ones.
    pub fn publish(&self, command: UiCommand) {
        let pushed = self.replay.lock().push(command);
        if let Some(frame) = pushed {
            // No client attached is fine: the ring keeps it.
            let _ = self.stream.send(frame);
        }
    }

    /// The router serving the wire.
    pub fn router(self: &Arc<Self>) -> axum::Router {
        axum::Router::new()
            .route(aura_ui_wire::WIRE_PATH, axum::routing::get(upgrade))
            .with_state(Arc::clone(self))
    }

    /// What a client attaching now gets first, and the stream after it,
    /// taken together so nothing falls between them.
    fn attach(&self, last_seq: Option<u64>) -> (Missed, broadcast::Receiver<(u64, String)>) {
        let replay = self.replay.lock();
        let stream = self.stream.subscribe();
        (replay.missed(last_seq), stream)
    }
}

async fn upgrade(State(door): State<Arc<Door>>, ws: WebSocketUpgrade) -> Response {
    ws.max_message_size(aura_ui_wire::MAX_FRAME)
        .on_upgrade(move |socket| serve_client(door, socket))
}

/// What a client said in its `Hello`.
struct Hello {
    token: String,
    client: String,
    drive: bool,
    last_seq: Option<u64>,
}

async fn serve_client(door: Arc<Door>, mut socket: WebSocket) {
    let Some(hello) = admit(&door, &mut socket).await else {
        return;
    };
    if door.clients.fetch_add(1, Ordering::SeqCst) >= MAX_CLIENTS {
        door.clients.fetch_sub(1, Ordering::SeqCst);
        refuse(&mut socket, "too many clients are attached to this hub").await;
        return;
    }
    let id = door.next_client.fetch_add(1, Ordering::SeqCst);
    if hello.drive {
        door.driver.send_replace(id);
    }
    tracing::info!(client = %hello.client, id, drive = hello.drive, "A client attached to the hub");
    let attached = Attached {
        door: Arc::clone(&door),
        id,
        token: hello.token,
    };
    attached.run(socket, hello.last_seq).await;
    door.clients.fetch_sub(1, Ordering::SeqCst);
    tracing::info!(client = %hello.client, id, "A client left the hub");
}

/// The client's `Hello`, once its version and token pass; `None` after
/// refusing or closing it.
async fn admit(door: &Door, socket: &mut WebSocket) -> Option<Hello> {
    let first = tokio::time::timeout(HELLO_WITHIN, socket.recv())
        .await
        .ok()??
        .ok()?;
    let Message::Text(text) = first else {
        return None;
    };
    let ClientFrame::Hello {
        wire,
        token,
        client,
        drive,
        last_seq,
    } = decode(&text).ok()?
    else {
        refuse(socket, "say hello first").await;
        return None;
    };
    if let Some(refused) = refusal(wire, WIRE_VERSION) {
        send(socket, &refused).await;
        return None;
    }
    if let Err(why) = door.doorman.admit(&token).await {
        refuse(socket, &why).await;
        return None;
    }
    Some(Hello {
        token,
        client,
        drive,
        last_seq,
    })
}

/// One attached client.
struct Attached {
    door: Arc<Door>,
    id: u64,
    token: String,
}

impl Attached {
    fn drives(&self) -> bool {
        *self.door.driver.borrow() == self.id
    }

    /// Welcome the client, replay what it missed, then stream until it
    /// leaves, falls behind or its sign-in lapses.
    async fn run(mut self, mut socket: WebSocket, last_seq: Option<u64>) {
        let (missed, mut stream) = self.door.attach(last_seq);
        let (from_start, frames) = match missed {
            Missed::After(frames) => (false, frames),
            Missed::FromStart(frames) => (true, frames),
        };
        let welcome = HubFrame::Welcome {
            wire: WIRE_VERSION,
            driver: self.drives(),
            from_start,
        };
        if !send(&mut socket, &welcome).await {
            return;
        }
        let mut sent = 0;
        for (seq, frame) in frames {
            sent = seq;
            if socket.send(Message::Text(frame.into())).await.is_err() {
                return;
            }
        }
        let mut driver = self.door.driver.subscribe();
        let mut recheck = tokio::time::interval(RECHECK_EVERY);
        recheck.tick().await;
        loop {
            let go_on = tokio::select! {
                frame = stream.recv() => self.forward(&mut socket, frame, &mut sent).await,
                message = socket.recv() => self.take(&mut socket, message).await,
                changed = driver.changed() => self.driver_changed(&mut socket, changed.is_ok()).await,
                _ = recheck.tick() => self.recheck(&mut socket).await,
            };
            if !go_on {
                return;
            }
        }
    }

    /// Send a streamed command not sent yet; false to stop.
    async fn forward(
        &self,
        socket: &mut WebSocket,
        frame: Result<(u64, String), broadcast::error::RecvError>,
        sent: &mut u64,
    ) -> bool {
        match frame {
            Ok((seq, _)) if seq <= *sent => true,
            Ok((seq, frame)) => {
                *sent = seq;
                socket.send(Message::Text(frame.into())).await.is_ok()
            }
            Err(broadcast::error::RecvError::Lagged(_)) => {
                detach(
                    socket,
                    "this client fell behind the hub; reconnect to catch up",
                )
                .await;
                false
            }
            Err(broadcast::error::RecvError::Closed) => false,
        }
    }

    /// Act on what the client sent; false to stop.
    async fn take(
        &mut self,
        socket: &mut WebSocket,
        message: Option<Result<Message, axum::Error>>,
    ) -> bool {
        let Some(Ok(message)) = message else {
            return false;
        };
        let Message::Text(text) = message else {
            return !matches!(message, Message::Close(_));
        };
        match decode::<ClientFrame>(&text) {
            Ok(ClientFrame::Event { event }) => {
                let Some(event) = crate::hub_client::session_event(event) else {
                    return false;
                };
                if !self.drives() {
                    return true;
                }
                // The wire already refuses these; checked again because
                // nothing a client sends may start a process here.
                if let Some(why) = refused_on_hub(&event) {
                    tracing::warn!(client = self.id, why, "A client's event was refused");
                    return true;
                }
                self.door.events.send(event).await.is_ok()
            }
            Ok(ClientFrame::Token { token }) => {
                self.token = token;
                self.recheck(socket).await
            }
            Ok(ClientFrame::Ping) => send(socket, &HubFrame::Pong).await,
            Ok(ClientFrame::Hello { .. }) | Err(_) => true,
        }
    }

    /// Tell a driver another client took over; it stays, read-only.
    async fn driver_changed(&self, socket: &mut WebSocket, open: bool) -> bool {
        if !open {
            return false;
        }
        if self.drives() {
            return true;
        }
        let detached = HubFrame::Detached {
            reason: "another client took over driving".into(),
        };
        send(socket, &detached).await
    }

    /// Check the client's token again; false (after telling it) when it no
    /// longer passes.
    async fn recheck(&self, socket: &mut WebSocket) -> bool {
        match self.door.doorman.admit(&self.token).await {
            Ok(()) => true,
            Err(why) => {
                detach(
                    socket,
                    &format!("your sign-in no longer lets you in: {why}"),
                )
                .await;
                false
            }
        }
    }
}

async fn send(socket: &mut WebSocket, frame: &HubFrame) -> bool {
    match encode(frame) {
        Ok(text) => socket.send(Message::Text(text.into())).await.is_ok(),
        Err(error) => {
            tracing::warn!(%error, "A hub frame could not be encoded");
            true
        }
    }
}

async fn refuse(socket: &mut WebSocket, reason: &str) {
    send(
        socket,
        &HubFrame::Refused {
            reason: reason.to_string(),
            update: None,
        },
    )
    .await;
}

async fn detach(socket: &mut WebSocket, reason: &str) {
    send(
        socket,
        &HubFrame::Detached {
            reason: reason.to_string(),
        },
    )
    .await;
}
