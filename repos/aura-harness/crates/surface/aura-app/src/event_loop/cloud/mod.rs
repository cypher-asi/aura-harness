//! The event loop's side of cloud agents: the footer switch, `/cloud`,
//! the HOST tab and the turns of agents that run on boxd machines.
//!
//! The [`CloudHub`] is built on first use, so a boxd key added later
//! works without a restart. Everything slow (a build, a hand-off, a turn)
//! runs on a task of its own; the loop keeps who moves and who works.
//!
//! ## Invariants
//!
//! - **One writer per agent.** A moving agent starts no work: what it is
//!   sent waits in its queue until the loop hears the move ended
//!   ([`Ended::Move`]), then goes where the agent runs now. A cloud agent's
//!   prompts and `/new` go to its node, never to the local kernel
//!   ([`CloudState::node_writes`] keeps `/resume`, `/rewind` and auth
//!   notes off its local record), and a recalled agent's local session is
//!   reopened from the record (which now holds what the node wrote) before
//!   its next local turn.
//! - **Only the loop frees an agent it was told about.** A task that ends
//!   a turn or a move says so on [`Shared::ended`] and leaves the agent
//!   busy, so no work the loop starts before it hears overlaps; only with
//!   no loop listening does the task free the agent itself.
//! - **A cloud turn settles what it was asked as a turn here does.** When
//!   the loop hears it ended ([`TurnOutcome`]), the channel questions and
//!   inbox requests it saw are answered from the conversation the hub
//!   copied back, or their senders told none is coming.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use aura_core_protocol::cloud::MeshProcess;
use aura_core_types::{AgentId, Placement};
use aura_engine_cloud::{BootEvent, BootReporter, BootStage, StageState};
use aura_store_db::Store;
use aura_ui::events::{
    BootLogLine, BootPlanStep, BootStageState, BootUpdate, MessageData, MessageRole, ProcessKind,
    ProcessStatus, ProcessSummary, ToolData,
};
use aura_ui::host::{HostAction, HostRow, HostView, PlacementState, PlacementView};
use aura_ui::sandbox::RemoteEntry;
use aura_ui::UiCommand;
use futures_util::future::BoxFuture;
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use super::agent_events::AgentUi;
use super::processes::RemoteRows;
use super::subagents::{lock, AgentHub};
use super::turns::Work;
use super::LoopState;
use crate::cloud::host_info;
use crate::cloud::hub::zns_agent;
use crate::cloud::{CloudHub, PlaceRequest, RemoteEvent};

mod account_machines;
mod archives;
mod blocked_starts;
pub(in crate::event_loop) mod board;
mod boot;
mod call_usage;
mod cancel_start;
pub(in crate::event_loop) mod canceller;
mod carry_work;
mod chat_reload;
mod connection;
mod copy_note;
mod disk_watch;
mod ended;
#[cfg(test)]
mod ended_tests;
pub(in crate::event_loop) mod follow;
#[cfg(test)]
mod follow_tests;
pub(in crate::event_loop) mod forward;
mod host_action;
pub(in crate::event_loop) mod hub_switch;
mod local_fallback;
mod machine;
mod member_start;
mod move_anyway;
mod moving;
pub(super) use archives::{on_archive, resume_archives};
mod new_session;
mod offline;
mod owners;
mod placement;
mod plan_choice;
mod plan_push;
mod publish;
pub(super) use publish::connect_archives;
mod recall_home;
mod renew_hub;
mod replace;
#[cfg(test)]
mod replace_tests;
mod revoke_hub;
#[cfg(test)]
mod saved_tests;
mod setup;
pub(in crate::event_loop) mod spawns;
#[cfg(test)]
mod spawns_tests;
pub(in crate::event_loop) mod steer;
pub(super) mod submit;
#[cfg(test)]
mod tests;
mod tool_view;
mod turn_marks;
mod update_note;
mod user_replace;
mod view;

#[cfg(test)]
pub(crate) use forward::forward_followed;

pub(super) use account_machines::handle_account_machines;
pub(in crate::event_loop) use blocked_starts::StartCause;
use blocked_starts::{start_within, StartFailure};
pub(in crate::event_loop) use boot::runner_boot;
#[cfg(test)]
pub(super) use boot::{fail_start_events, show_start_events, show_turn_events};
use boot::{BootConsoleUi, BootKind};
pub(in crate::event_loop) use cancel_start::{cancel_start, is_letting_go, start_under_way};
use cancel_start::{settled_cancelled, until_cancelled, Starts, CANCELLED_NOTE};
use connection::connect;
pub(super) use connection::finish_connection;
#[cfg(test)]
pub(super) use connection::kept_agents;
pub(super) use ended::handle_ended;
pub(super) use host_action::handle_host_action;
#[cfg(test)]
pub(in crate::event_loop) use machine::machine_views;
pub(in crate::event_loop) use machine::node_offers_ship;
use machine::MachineRows;
pub(super) use machine::{
    list_sandbox, read_agent_file, read_sandbox_file, refresh_machine_plans, MachinePlans,
};
pub(super) use member_start::{retry_start, start_in_cloud};
use member_start::{Start, START_TIMEOUT};
use moving::MoveMark;
pub(super) use new_session::new_session;
pub(super) use owners::archive_refusal;
use owners::foreign_owner;
#[cfg(test)]
use owners::refusal_for;
pub(super) use placement::{handle_set_placement, refresh_reach, remember_destination};
pub(super) use plan_push::{on_auth_change, restore_owner};
use publish::start_publisher;
pub(super) use publish::{mark_saved_agents, start};
pub(super) use replace::handle_machine_ask;
pub(super) use setup::handle_setup;
use spawns::spawned_on_machine;
#[cfg(test)]
use submit::plan_of_model;
#[cfg(test)]
pub(super) use submit::refused;
pub(super) use submit::{start_queued, submit, STOPPED};
use view::{build_view, placement_state};

/// What a cloud task tells the loop it is done with.
#[derive(Debug)]
pub(super) enum Ended {
    /// The agent's cloud turn, and how it went; `/new` has no outcome
    Turn(AgentId, Option<TurnOutcome>),
    /// The agent's move between machines, whichever way it went
    Move(AgentId),
    /// A successful explicit recall, with the user who requested it.
    Returned(AgentId, aura_core_auth::Owner),
    /// The restore of a member's worktree here, which held its work
    /// ([`moving::hold_for_restore`])
    Restored(AgentId),
}

/// How a cloud turn went, for what its agent was asked: the channel
/// questions and inbox requests the turn saw are answered from its
/// conversation, or dropped, as a turn here settles them.
#[derive(Debug)]
pub(super) struct TurnOutcome {
    /// Why it stopped before finishing; `None` when it finished.
    pub(super) failure: Option<String>,
    /// Its conversation as its machine left it, copied here; `None`
    /// when the copy failed. A failed copy can also leave the one an
    /// earlier turn made.
    pub(super) messages: Option<Vec<aura_model::Message>>,
    /// What it said last, as its reply streamed here; `None` when none
    /// streamed (a turn followed from its record)
    pub(super) said: Option<String>,
}

/// Shared between the loop and its tasks.
#[derive(Default)]
struct Shared {
    hub: Mutex<Option<Arc<CloudHub>>>,
    /// Agents being moved, each held by a [`MoveMark`].
    moving: Mutex<HashSet<AgentId>>,
    /// Placed coordinators waiting on their hub. They can already run work.
    checking_hub: Mutex<HashSet<AgentId>>,
    /// The cloud agents the hub's saved placements name, marked while the
    /// hub is down ([`offline::load_saved`])
    saved: Mutex<std::collections::HashMap<AgentId, aura_engine_cloud::hub::SavedPlacement>>,
    /// New members whose cloud start failed, and why, until the loop hears
    /// their move ended
    failed_starts: Mutex<std::collections::HashMap<AgentId, StartFailure>>,
    /// Wakes the HOST publisher before its next refresh is due.
    changed: tokio::sync::Notify,
    /// Cloud agents with a turn running, and how to stop it.
    running: Mutex<std::collections::HashMap<AgentId, CancellationToken>>,
    steered: steer::Steered,
    /// Detached turns that must preserve work instead of settling their tasks.
    fallback_turns: Mutex<HashSet<AgentId>>,
    /// Original prompts for turns refused before they started. Explicit
    /// handbacks discard them because their machine may have taken the work.
    turn_prompts: Mutex<std::collections::HashMap<AgentId, crate::event_loop::turns::Prompt>>,
    /// Agents whose local session is older than their record.
    stale: Mutex<HashSet<AgentId>>,
    /// Where an ended turn or move is said, once the loop listens
    /// ([`CloudState::take_ended`]).
    ended: Mutex<Option<tokio::sync::mpsc::UnboundedSender<Ended>>>,
    /// The plans last read from each cloud agent's machine (path and
    /// text), shown while it sleeps.
    plans: Mutex<std::collections::HashMap<AgentId, Vec<(String, String)>>>,
    /// Moves and destroys the user was warned of, until asked again
    confirms: move_anyway::Confirms,
    /// Member starts under way, each cancellable ([`cancel_start`])
    starts: Starts,
    /// The coordinator's switch's hooks for tests ([`hub_switch`])
    hub_switch: hub_switch::SwitchHooks,
}

impl Shared {
    /// Refresh the footer switches and the HOST tab now, so the switch a
    /// click turned shows where its agent really is without waiting for
    /// the next refresh. Wakes that come while one is under way make one
    /// more.
    fn publish_now(&self) {
        self.changed.notify_one();
    }

    /// `agent`'s cloud turn (or `/new`) is over, as `outcome` says. The
    /// loop frees it, settles what the turn was asked and starts what it
    /// queued meanwhile, so nothing sent while the turn ended overtakes
    /// that; with no loop listening it is freed here.
    fn end_turn(&self, agent: AgentId, outcome: Option<TurnOutcome>) {
        if !self.tell_loop(Ended::Turn(agent, outcome)) {
            self.running.lock().remove(&agent);
        }
    }

    /// Say `ended` to the loop. Returns whether one listens.
    fn tell_loop(&self, ended: Ended) -> bool {
        self.ended
            .lock()
            .as_ref()
            .is_some_and(|loop_tx| loop_tx.send(ended).is_ok())
    }
}

/// The loop's cloud state.
#[derive(Default)]
pub(crate) struct CloudState {
    store: Option<Arc<dyn Store>>,
    shared: Arc<Shared>,
    publisher: Option<tokio::task::JoinHandle<()>>,
    connecting: Option<connection::Connection>,
    /// Moves requested while the hub is starting. MoveMark excludes duplicates.
    pending_moves: Vec<placement::PendingMove>,
    /// The hub's folder, whose saved placements name the cloud agents
    /// while the hub is down ([`offline`])
    saved: Option<PathBuf>,
}

impl CloudState {
    /// Cloud state over the main `store`.
    pub(super) fn new(store: Option<Arc<dyn Store>>) -> Self {
        Self {
            store,
            shared: Arc::default(),
            publisher: None,
            connecting: None,
            pending_moves: Vec::new(),
            saved: Some(cloud_home()),
        }
    }

    /// Whether `agent` runs on a cloud machine.
    pub(super) fn is_cloud(&self, agent: AgentId) -> bool {
        self.shared
            .hub
            .lock()
            .as_ref()
            .is_some_and(|hub| hub.is_placed(agent))
    }

    /// Whether `agent` is being moved.
    pub(super) fn is_moving(&self, agent: AgentId) -> bool {
        self.shared.moving.lock().contains(&agent)
    }

    /// Whether the local kernel must leave `agent`'s record alone: it
    /// runs on a cloud machine, whose node writes it, or is being moved.
    pub(super) fn node_writes(&self, agent: AgentId) -> bool {
        self.is_running(agent)
            || self.is_moving(agent)
            || self.machine_of(agent).is_some()
            || self.awaiting_connection(agent)
    }

    /// The cloud agent on whose machine `agent` was spawned, by it or by
    /// an agent it spawned there: that machine runs `agent`.
    pub(super) fn machine_root(&self, agent: AgentId) -> Option<AgentId> {
        self.hub()?.machine_root(agent)
    }

    /// The cloud agent whose machine runs `agent`: `agent` itself, or the
    /// one on whose machine it was spawned ([`Self::machine_root`]).
    pub(super) fn machine_of(&self, agent: AgentId) -> Option<AgentId> {
        let hub = self.hub()?;
        if hub.is_placed(agent) {
            Some(agent)
        } else {
            hub.machine_root(agent)
        }
    }

    /// Forget `agent`'s local session if it is older than its record.
    pub(super) fn take_stale(&self, agent: AgentId) -> bool {
        self.shared.stale.lock().remove(&agent)
    }

    /// The agents with a cloud turn (or `/new`) under way.
    pub(in crate::event_loop) fn cloud_turn_agents(&self) -> Vec<AgentId> {
        self.shared.running.lock().keys().copied().collect()
    }

    /// Whether `agent` has a cloud turn (or `/new`) under way.
    pub(super) fn is_running(&self, agent: AgentId) -> bool {
        self.shared.running.lock().contains_key(&agent)
    }

    /// Stop `agent`'s cloud turn. Returns whether one was running.
    pub(super) fn cancel(&self, agent: AgentId) -> bool {
        self.shared
            .running
            .lock()
            .get(&agent)
            .map(CancellationToken::cancel)
            .is_some()
    }

    /// The cloud turns (and `/new`) and moves that ended, each to be
    /// freed with [`Self::free`].
    pub(super) fn take_ended(&self) -> tokio::sync::mpsc::UnboundedReceiver<Ended> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        *self.shared.ended.lock() = Some(tx);
        rx
    }

    /// Let the agent whose turn or move `ended` take work again. Returns
    /// the agent, and how its turn went if it was one.
    pub(super) fn free(&self, ended: Ended) -> (AgentId, Option<TurnOutcome>) {
        match ended {
            Ended::Turn(agent, outcome) => {
                self.shared.running.lock().remove(&agent);
                (agent, outcome)
            }
            Ended::Move(agent) | Ended::Returned(agent, _) | Ended::Restored(agent) => {
                self.shared.moving.lock().remove(&agent);
                self.shared.publish_now();
                (agent, None)
            }
        }
    }

    pub(super) fn hub(&self) -> Option<Arc<CloudHub>> {
        self.shared.hub.lock().clone()
    }
}

/// The hub's cloud home, `AURA_HOME/cloud`: its placements, snapshot
/// index and saved patches.
pub(crate) fn cloud_home() -> PathBuf {
    aura_config::AuraHome::resolve()
        .map_or_else(|_| PathBuf::from("aura_data"), |home| home.path)
        .join("cloud")
}

async fn system(state: &LoopState<'_>, agent: AgentId, text: impl Into<String>) {
    AgentUi::new(state.commands.clone(), agent)
        .send(UiCommand::ShowMessage(MessageData::new(
            MessageRole::System,
            text,
        )))
        .await;
}

impl Drop for CloudState {
    fn drop(&mut self) {
        self.connecting.take();
        if let Some(publisher) = self.publisher.take() {
            publisher.abort();
        }
        if let Some(hub) = self.shared.hub.lock().take() {
            hub.shutdown();
        }
    }
}
