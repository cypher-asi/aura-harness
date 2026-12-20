//! Following a turn's chat run on its node to its end: on the socket the
//! turn was asked on, on sockets attached again when one drops, and from
//! a hub started after a crash or a quit, which finds the turn by the
//! mark on its placement ([`CloudHub::follow_turn`], in [`super::reopen`]). The node runs the
//! turn whether or not a socket is attached.
//!
//! A turn's mark goes only once its run is known to have ended: its end
//! was seen, the node says the run is gone, or the hub stopped it. When
//! the hub stops watching for another reason (the machine can't be woken,
//! the node stopped answering, the turn ran past [`TURN_TIMEOUT`] and
//! couldn't be stopped), the turn is reported failed and its mark stays
//! ([`CloudHub::unsettled_run`]), so the node is never restarted under a
//! turn that may still run. A later turn's mark replaces it.

use std::time::Duration;

use aura_core_protocol::{InboundMessage, OutboundMessage, TurnInput};
use aura_core_types::time::now_ms;
use aura_core_types::{AgentId, TransactionType};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::boot::BootEvent;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

use crate::{CloudError, CloudResult};

use super::node_client::NodeClient;
use super::outbound::map_outbound;
use super::turn::{connect_run, NodeSocket, RemoteEvent};
use super::turn_input::input_frame;
use super::{CloudHub, MIRROR_EVERY, TURN_TIMEOUT};
use replay::{CaughtUpBy, Showing};

mod activity;
mod replay;

/// First wait before attaching to a run again; it doubles each time, up
/// to [`LONGEST_RETRY`].
const FIRST_RETRY: Duration = Duration::from_secs(1);
const LONGEST_RETRY: Duration = Duration::from_secs(30);
/// How long a node may go unanswering before the turn counts as lost.
const GIVE_UP_AFTER: Duration = Duration::from_secs(15 * 60);
/// Failed tries at attaching to a run before its chat is told.
const WARN_AFTER: u32 = 2;
/// Entries read at a time looking for a turn's reply.
const SCAN_BATCH: usize = 500;

/// How a turn the hub watched came to an end.
pub(super) enum StreamEnd {
    /// The turn is over as the result says, or the hub stopped watching
    /// it on purpose (the user stopped it, it ran too long, its node
    /// stopped answering).
    Seen(CloudResult<()>),
    /// The hub let go of it as it ran on: the hub stopped, or no one
    /// listens any more. Its mark stays for the next hub.
    Left,
}

/// What a turn's chat is sent of its stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shown {
    /// Every event, as it streams.
    Live,
    /// How it ends and its title, and [`RemoteEvent::Copied`] as its
    /// entries come in: an attached socket replays what may have been
    /// shown already. Live from the end of its replay, at the node's
    /// marker or once the replay goes quiet ([`replay`]).
    Quiet,
}

/// How one socket of a run ended.
enum Relayed {
    Ended(StreamEnd),
    /// It closed or broke first; the run may well go on.
    Dropped(CloudError),
}

/// One try at attaching to a run.
enum Attempt {
    Attached(Box<NodeSocket>),
    /// The run is gone: its turn ended as this says.
    Gone(StreamEnd),
    /// The node didn't answer or refused the socket; the run may go on.
    Failed(CloudError),
}

/// What a turn's chat says while its stream can't be attached to.
fn attach_warning(err: &CloudError) -> String {
    format!("Could not attach to the turn's stream on its cloud machine yet ({err}); trying again.")
}

/// A chat run on a node carrying `agent`'s marked turn.
pub(super) struct RunWatch<'a> {
    pub(super) hub: &'a CloudHub,
    pub(super) node: &'a NodeClient,
    pub(super) agent: AgentId,
    pub(super) run_id: &'a str,
    /// The record's head before the turn: its reply comes after it.
    pub(super) head: u64,
}

impl CloudHub {
    /// Whether `agent`'s record here has an agent message after `head`.
    pub(super) fn replied_since(&self, agent: AgentId, head: u64) -> bool {
        let mut from = head + 1;
        loop {
            let Ok(entries) = self.store.scan_record(agent, from, SCAN_BATCH) else {
                return false;
            };
            if entries
                .iter()
                .any(|entry| entry.tx.tx_type == TransactionType::AgentMsg)
            {
                return true;
            }
            match entries.last() {
                Some(last) if entries.len() == SCAN_BATCH => from = last.seq + 1,
                _ => return false,
            }
        }
    }
}

/// When a turn asked for at `started_ms` has run too long.
pub(super) fn deadline_from(started_ms: u64) -> Instant {
    let limit = u64::try_from(TURN_TIMEOUT.as_millis()).unwrap_or(u64::MAX);
    let left = started_ms.saturating_add(limit).saturating_sub(now_ms());
    Instant::now() + Duration::from_millis(left)
}

fn timed_out_error() -> CloudError {
    CloudError::Timeout {
        op: "turn",
        after: TURN_TIMEOUT,
    }
}

impl RunWatch<'_> {
    /// Follow the run until its turn ends or `deadline` passes: on
    /// `socket` while it lasts, then on sockets attached again, which
    /// are [`Shown::Quiet`]. What comes on `input` for the turn goes to
    /// the socket attached at the time, waiting while none is.
    pub(super) async fn follow(
        &self,
        socket: Option<NodeSocket>,
        input: &mut mpsc::UnboundedReceiver<TurnInput>,
        mut shown: Shown,
        tx: &mpsc::Sender<RemoteEvent>,
        cancel: &CancellationToken,
        deadline: Instant,
    ) -> StreamEnd {
        let mut socket = socket;
        loop {
            let open = match socket.take() {
                Some(open) => open,
                None => match self.attach(tx, cancel, deadline).await {
                    Ok(open) => open,
                    Err(end) => return end,
                },
            };
            let relayed =
                tokio::time::timeout_at(deadline, self.relay(open, input, shown, tx, cancel)).await;
            match relayed {
                Err(_) => return self.timed_out().await,
                Ok(Relayed::Ended(end)) => return end,
                Ok(Relayed::Dropped(err)) => {
                    tracing::info!(agent = %self.agent, run = self.run_id, error = %err, "a cloud turn's stream dropped; attaching to it again");
                    shown = Shown::Quiet;
                    let status = RemoteEvent::Status("Reconnecting to the cloud machine".into());
                    if tx.send(status).await.is_err() {
                        return StreamEnd::Left;
                    }
                }
            }
        }
    }

    /// A socket attached to the run again, once its node answers. When
    /// the run is gone its turn ended unseen ([`Self::ended_unseen`]).
    async fn attach(
        &self,
        tx: &mpsc::Sender<RemoteEvent>,
        cancel: &CancellationToken,
        deadline: Instant,
    ) -> Result<NodeSocket, StreamEnd> {
        let mut wait = FIRST_RETRY;
        let mut attempt = 0;
        let give_up = Instant::now() + GIVE_UP_AFTER;
        loop {
            if cancel.is_cancelled() {
                // No socket to say it on.
                return Err(self.stop_or_keep(self.stopped()).await);
            }
            attempt += 1;
            match self.attach_once(tx).await {
                Attempt::Attached(socket) => return Ok(*socket),
                Attempt::Gone(end) => return Err(end),
                Attempt::Failed(err) => self.attach_failed(tx, attempt, wait, &err).await,
            }
            let next = Instant::now() + wait;
            if next >= deadline {
                return Err(self.timed_out().await);
            }
            if next >= give_up {
                // The node stopped answering: the run may go on there.
                return Err(self.unsettled(self.closed()));
            }
            tokio::select! {
                () = cancel.cancelled() => {}
                () = self.hub.stop.cancelled() => return Err(StreamEnd::Left),
                () = tokio::time::sleep_until(next) => {}
            }
            wait = (wait * 2).min(LONGEST_RETRY);
        }
    }

    /// One try at attaching to the run.
    async fn attach_once(&self, tx: &mpsc::Sender<RemoteEvent>) -> Attempt {
        match self.node.run_alive(self.run_id).await {
            Ok(false) => Attempt::Gone(self.ended_unseen(tx).await),
            Ok(true) => match connect_run(self.node, self.run_id).await {
                Ok(socket) => {
                    let status = RemoteEvent::Status(super::RECONNECTED.into());
                    let _ = tx.send(status).await;
                    Attempt::Attached(Box::new(socket))
                }
                Err(err) => Attempt::Failed(err),
            },
            Err(err) => Attempt::Failed(err),
        }
    }

    /// Note that try `attempt` at attaching failed as `err` says, tried
    /// again after `wait`. The chat hears of it once, when it fails
    /// [`WARN_AFTER`] times running: a turn that only shows its working
    /// line meanwhile would look silent.
    async fn attach_failed(
        &self,
        tx: &mpsc::Sender<RemoteEvent>,
        attempt: u32,
        wait: Duration,
        err: &CloudError,
    ) {
        tracing::info!(agent = %self.agent, run = self.run_id, attempt, retry_in = ?wait, error = %err, "could not attach to a cloud turn's stream yet");
        if attempt == WARN_AFTER {
            let _ = tx.send(RemoteEvent::Warning(attach_warning(err))).await;
        }
    }

    /// The turn ran past [`TURN_TIMEOUT`]: stop its run, its mark kept
    /// unless the run is then known to be gone.
    async fn timed_out(&self) -> StreamEnd {
        self.stop_or_keep(timed_out_error()).await
    }

    /// Stop the run and end the turn as `why`. Its mark goes only once
    /// the node says the run is gone.
    async fn stop_or_keep(&self, why: CloudError) -> StreamEnd {
        if let Err(err) = self.node.stop_run(self.run_id).await {
            tracing::debug!(run = self.run_id, error = %err, "could not stop a cloud run");
        }
        match self.node.run_alive(self.run_id).await {
            Ok(false) => StreamEnd::Seen(Err(why)),
            _ => self.unsettled(why),
        }
    }

    /// End the turn as `why` without knowing its run ended: its mark
    /// stays ([`CloudHub::unsettled_run`]).
    fn unsettled(&self, why: CloudError) -> StreamEnd {
        tracing::warn!(agent = %self.agent, run = self.run_id, error = %why, "stopped watching a cloud turn that may still run; its mark stays");
        self.hub.unsettled_run(self.run_id);
        StreamEnd::Seen(Err(why))
    }

    /// How the turn ended while no socket watched, its run gone: copy
    /// the record, then it replied if an agent message follows the
    /// turn's start.
    async fn ended_unseen(&self, tx: &mpsc::Sender<RemoteEvent>) -> StreamEnd {
        let note = BootEvent::Fact {
            key: "turn".into(),
            value: "its stream missed the end; collecting its reply".into(),
        };
        let _ = tx.send(RemoteEvent::Boot(note)).await;
        if !self.copy(Shown::Quiet, tx).await {
            return StreamEnd::Left;
        }
        if self.hub.replied_since(self.agent, self.head) {
            let _ = tx.send(RemoteEvent::Done(Box::default())).await;
            return StreamEnd::Seen(Ok(()));
        }
        StreamEnd::Seen(Err(CloudError::Node {
            node: self.node.node().to_string(),
            op: "turn",
            message: "its stream missed the end, without a reply".into(),
        }))
    }

    /// Show what `socket` carries of the turn as `shown` says, copying
    /// the record as it runs, until the turn ends or the socket drops.
    /// What comes on `input` meanwhile is written to the socket.
    async fn relay(
        &self,
        socket: NodeSocket,
        input: &mut mpsc::UnboundedReceiver<TurnInput>,
        shown: Shown,
        tx: &mpsc::Sender<RemoteEvent>,
        cancel: &CancellationToken,
    ) -> Relayed {
        let (mut sink, mut stream) = socket.split();
        let mut showing = Showing::new(shown);
        let mut activity = activity::Clock::default();
        let mut mirror = tokio::time::interval(MIRROR_EVERY);
        mirror.tick().await;
        // From a node that never marks the end of its replay, the replay
        // is over once the socket goes quiet, or has had its time.
        let opened = Instant::now();
        let settle = tokio::time::sleep_until(replay::settles_at(opened, opened));
        tokio::pin!(settle);
        loop {
            tokio::select! {
                () = cancel.cancelled() => {
                    let cancel = serde_json::to_string(&InboundMessage::Cancel).unwrap_or_default();
                    let _ = sink.send(Message::Text(cancel.into())).await;
                    return Relayed::Ended(StreamEnd::Seen(Err(self.stopped())));
                }
                () = self.hub.stop.cancelled() => return Relayed::Ended(StreamEnd::Left),
                _ = mirror.tick() => {
                    activity.check_if_quiet(self.node, self.run_id);
                    if !self.copy(showing.shown(), tx).await {
                        return Relayed::Ended(StreamEnd::Left);
                    }
                }
                status = activity.result() => {
                    let Some(status) = status else {
                        return Relayed::Ended(self.ended_unseen(tx).await);
                    };
                    if tx.send(RemoteEvent::Status(status)).await.is_err() {
                        return Relayed::Ended(StreamEnd::Left);
                    }
                }
                () = &mut settle, if showing.shown() == Shown::Quiet => {
                    if let Some(end) = self.catch_up(&mut showing, CaughtUpBy::Quiet, tx).await {
                        return Relayed::Ended(end);
                    }
                }
                Some(sent) = input.recv() => {
                    // Text a failed write loses is missing from the
                    // conversation the turn's end copies.
                    let _ = sink.send(input_frame(sent)).await;
                }
                frame = stream.next() => {
                    activity.hear(frame.as_ref());
                    settle.as_mut().reset(replay::settles_at(opened, Instant::now()));
                    if let Some(relayed) = self.on_frame(frame, &mut showing, tx).await {
                        return relayed;
                    }
                }
            }
        }
    }

    /// What the socket's next `frame` makes of the relay: `Some` once the
    /// socket dropped or the turn is over.
    async fn on_frame(
        &self,
        frame: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>,
        showing: &mut Showing,
        tx: &mpsc::Sender<RemoteEvent>,
    ) -> Option<Relayed> {
        match frame {
            None => Some(Relayed::Dropped(self.closed())),
            Some(Err(err)) => Some(Relayed::Dropped(CloudError::Transport {
                endpoint: self.node.base().to_string(),
                message: err.to_string(),
            })),
            Some(Ok(frame)) => self
                .take_frame(frame, showing, tx)
                .await
                .map(Relayed::Ended),
        }
    }

    /// Pass on one frame as `showing` says; `Some` once the turn is over
    /// or no one listens. How the turn ends goes on at once, replayed or
    /// not.
    async fn take_frame(
        &self,
        frame: Message,
        showing: &mut Showing,
        tx: &mpsc::Sender<RemoteEvent>,
    ) -> Option<StreamEnd> {
        let Message::Text(text) = frame else {
            return None;
        };
        let message = serde_json::from_str::<OutboundMessage>(&text).ok()?;
        if replay::ends_replay(&message) {
            return self.catch_up(showing, CaughtUpBy::Marker, tx).await;
        }
        match map_outbound(message)? {
            RemoteEvent::Failed(err) => Some(StreamEnd::Seen(Err(CloudError::Node {
                node: self.node.node().to_string(),
                op: "turn",
                message: err,
            }))),
            event @ RemoteEvent::Done(_) => {
                let _ = tx.send(event).await;
                Some(StreamEnd::Seen(Ok(())))
            }
            // State rather than stream: a chat shown from its record
            // still takes its title and its todo list.
            event @ (RemoteEvent::Title(_) | RemoteEvent::Todos(_)) => {
                tx.send(event).await.is_err().then_some(StreamEnd::Left)
            }
            event if showing.shown() == Shown::Live => {
                tx.send(event).await.is_err().then_some(StreamEnd::Left)
            }
            event => {
                showing.keep(event);
                None
            }
        }
    }

    /// The socket replayed what the run sent before, as `by` tells: copy
    /// the record, show the chat from it, then the step under way, and
    /// the rest live. A socket live already has nothing to catch up on.
    async fn catch_up(
        &self,
        showing: &mut Showing,
        by: CaughtUpBy,
        tx: &mpsc::Sender<RemoteEvent>,
    ) -> Option<StreamEnd> {
        if showing.shown() == Shown::Live {
            return None;
        }
        // Said once, below, whether or not entries came in.
        if !self.copy(Shown::Live, tx).await {
            return Some(StreamEnd::Left);
        }
        let under_way = showing.go_live();
        tracing::info!(agent = %self.agent, run = self.run_id, replayed = under_way.len(), by = by.as_str(), "caught up on a cloud turn; following it live");
        for event in std::iter::once(RemoteEvent::CaughtUp).chain(under_way) {
            if tx.send(event).await.is_err() {
                return Some(StreamEnd::Left);
            }
        }
        None
    }

    /// Copy what the node wrote since the last copy, saying so to a
    /// [`Shown::Quiet`] chat. Returns whether anyone still listens.
    pub(super) async fn copy(&self, shown: Shown, tx: &mpsc::Sender<RemoteEvent>) -> bool {
        match self.hub.mirror_from(self.node, self.agent).await {
            Ok(copied) if copied > 0 && shown == Shown::Quiet => {
                tx.send(RemoteEvent::Copied).await.is_ok()
            }
            Ok(_) => !tx.is_closed(),
            Err(err) => {
                tracing::debug!(agent = %self.agent, error = %err, "could not copy a cloud turn's record");
                !tx.is_closed()
            }
        }
    }

    fn stopped(&self) -> CloudError {
        CloudError::BadState {
            machine: self.node.node().to_string(),
            state: "cancelled".into(),
            op: "finish the turn",
        }
    }

    fn closed(&self) -> CloudError {
        CloudError::Node {
            node: self.node.node().to_string(),
            op: "stream",
            message: "closed before the turn ended".into(),
        }
    }
}
