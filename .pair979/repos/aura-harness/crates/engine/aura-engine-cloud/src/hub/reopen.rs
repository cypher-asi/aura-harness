//! Taking a cloud member back up when Aura reopens while its machine
//! still has (or had) a turn: one sequence, in order, with one owner per
//! agent ([`CloudHub::follow_turn`]).
//!
//! ## The sequence
//!
//! The app runs its startup steps in order (`event_loop/startup.rs`); its
//! `Cloud` step starts the hub, then follows each marked turn, before its
//! `Resume` step resumes anything else the quit cut short.
//!
//! 1. **Locate.** [`CloudHub::start_reported`] takes back each placed
//!    agent's machine from boxd, unclaimed. Machines with no marked turn
//!    are caught up in the background (`catch_up`); a marked one is left
//!    to its follow.
//! 2. **Own.** The app follows each marked turn
//!    ([`CloudHub::unfinished_turns`], then [`CloudHub::follow_turn`]),
//!    which first registers the agent's turn as streamed here. From then
//!    on the agent is its follow's alone: it is no longer an unfinished
//!    turn, so no second follow starts, and no copy but the follow's
//!    runs for it (`copy_soon` passes over it).
//! 3. **Claim once.** The follow claims the node, without waking a
//!    machine that is up ([`CloudHub::reconnect_for_turn`]), under the
//!    per-agent claim gate. A machine that sleeps is woken, since its
//!    turn ended there and must be copied.
//! 4. **Catch up.** It copies the record up to the node's head, then ends
//!    the reconnect's last stage and says it reconnected: one console
//!    per reconnect, closed with every stage done.
//! 5. **Decide once.** It asks the node whether the turn's run is still
//!    there. Gone: the turn ended while no app watched, done when the
//!    record has its reply and cut short otherwise. There: it attaches,
//!    the socket replays what the run sent, then (at the node's marker,
//!    or once the replay goes quiet) the chat is shown from the record
//!    and the turn streams live ([`RemoteEvent::CaughtUp`]).
//! 6. **Settle.** When the turn ends, its record, session and runs are
//!    copied, its mark goes and the stream ends. The app then settles
//!    what the turn was asked and starts the agent's queued work; a turn
//!    cut short is asked to carry on.
//!
//! ## Invariants
//!
//! - At most one follow per agent: [`CloudHub::unfinished_turns`] leaves
//!   out agents whose turn is streamed, and the follow registers before
//!   its first await.
//! - While a turn is followed, only its follow copies the agent's record,
//!   so its chat hears of every entry copied ([`RemoteEvent::Copied`]).
//! - The node is claimed at most once per follow, and never restarted or
//!   updated under a marked turn.
//! - A turn's mark goes only once its run is known to have ended; a hub
//!   that lets go of it otherwise keeps the mark for the next.
//! - Nothing runs the agent here meanwhile: the app counts it as working
//!   from the moment its follow starts, so resuming, queues and the
//!   inbox pass over it. Opening its chat restores a checkpoint for
//!   display only; its node is its record's one writer.

use std::sync::Arc;

use aura_core_types::AgentId;
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::Instrument;

use crate::boot::{BootEvent, BootStage, StageState};

use super::follow::{deadline_from, RunWatch, Shown, StreamEnd};
use super::machine_work::HeldTurn;
use super::marks::TurnMark;
use super::reconnect::RECONNECTED;
use super::turn::RemoteEvent;
use super::CloudHub;

impl CloudHub {
    /// Follow `agent`'s turn `mark`, asked for by an earlier hub, to its
    /// end as the module's sequence says, as [`Self::run_turn`] streams
    /// one it asks for. Its stream says how the turn ends, with
    /// [`RemoteEvent::Copied`] each time entries of it came in.
    #[must_use]
    pub fn follow_turn(
        self: &Arc<Self>,
        agent: AgentId,
        mark: TurnMark,
        cancel: CancellationToken,
    ) -> mpsc::Receiver<RemoteEvent> {
        let (tx, rx) = mpsc::channel(256);
        // Owned from now, before anything awaits: no second follow starts.
        let held = self.held_streaming_turn(&agent.to_hex(), mark.run_id.clone());
        let hub = Arc::clone(self);
        let task = async move { hub.reopen_turn(agent, &mark, held, &tx, &cancel).await };
        let local = self.fallback_token(agent);
        tokio::spawn(async move {
            tokio::select! {
                biased;
                () = local.cancelled() => {}
                () = task.instrument(tracing::info_span!("follow", %agent)) => {}
            }
        });
        rx
    }

    /// The sequence of [`Self::follow_turn`], from the claim on.
    async fn reopen_turn(
        self: &Arc<Self>,
        agent: AgentId,
        mark: &TurnMark,
        mut held: HeldTurn,
        tx: &mpsc::Sender<RemoteEvent>,
        cancel: &CancellationToken,
    ) {
        let hex = agent.to_hex();
        // Its machine runs the turn: reconnect, never wake or update.
        let reached = match self.reconnect_for_turn(&hex, tx).await {
            Ok(reached) => reached,
            Err(err) => {
                // The run may well go on there: its mark stays for a
                // later look, and the node isn't restarted under it.
                tracing::info!(agent = %hex, run = %mark.run_id, error = %err, "could not reach a marked cloud turn; its mark stays");
                let _ = tx.send(RemoteEvent::Failed(err.to_string())).await;
                return;
            }
        };
        let node = reached.node;
        let guard = self.fleet.begin_work(&hex);
        let watch = RunWatch {
            hub: self,
            node: &node,
            agent,
            run_id: &mark.run_id,
            head: mark.head,
        };
        let attaching = Instant::now();
        let caught_up = watch.copy(Shown::Quiet, tx).await;
        if reached.reattaching {
            reattached(tx, attaching).await;
        }
        let end = if caught_up {
            let deadline = deadline_from(mark.started_ms);
            watch
                .follow(None, &mut held.input, Shown::Quiet, tx, cancel, deadline)
                .await
        } else {
            StreamEnd::Left
        };
        // Text sent from here on starts a turn of its own; the agent
        // stays its follow's until its mark is settled.
        held.input.close();
        self.finish_turn(&node, agent, Some(&mark.run_id), end, guard, tx)
            .await;
        drop(held);
    }
}

/// End the [`BootStage::Reattach`] stage begun at `attaching`, then say
/// the turn is followed: the console's end, once every stage is done.
async fn reattached(tx: &mpsc::Sender<RemoteEvent>, attaching: Instant) {
    let ms = u64::try_from(attaching.elapsed().as_millis()).unwrap_or(u64::MAX);
    let done = BootEvent::Stage {
        stage: BootStage::Reattach,
        state: StageState::Done { ms },
    };
    let _ = tx.send(RemoteEvent::Boot(done)).await;
    let _ = tx.send(RemoteEvent::Status(RECONNECTED.into())).await;
}
