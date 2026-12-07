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

mod blocked_starts;
pub(in crate::event_loop) mod board;
mod boot;
mod call_usage;
mod cancel_start;
pub(in crate::event_loop) mod canceller;
mod carry_work;
<<<<<<< upstream
mod connection;
=======
mod chat_reload;
>>>>>>> feature
mod copy_note;
mod disk_watch;
mod ended;
#[cfg(test)]
mod ended_tests;
pub(in crate::event_loop) mod follow;
#[cfg(test)]
mod follow_tests;
pub(in crate::event_loop) mod forward;
<<<<<<< upstream
mod local_fallback;
=======
mod host_action;
>>>>>>> feature
mod machine;
mod member_start;
mod move_anyway;
mod moving;
mod new_session;
mod offline;
mod owners;
mod placement;
mod plan_push;
mod publish;
mod recall_home;
mod replace;
#[cfg(test)]
mod replace_tests;
#[cfg(test)]
mod saved_tests;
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

pub(in crate::event_loop) use blocked_starts::StartCause;
use blocked_starts::{start_within, watch_snapshot_stage, StartFailure};
#[cfg(test)]
pub(super) use boot::{fail_start_events, show_start_events, show_turn_events};
use boot::{BootConsoleUi, BootKind};
pub(in crate::event_loop) use cancel_start::{cancel_start, is_letting_go, start_under_way};
use cancel_start::{settled_cancelled, until_cancelled, Starts, CANCELLED_NOTE};
use connection::connect;
pub(super) use connection::finish_connection;
pub(super) use ended::handle_ended;
pub(super) use host_action::handle_host_action;
#[cfg(test)]
pub(in crate::event_loop) use machine::machine_views;
pub(in crate::event_loop) use machine::node_offers_ship;
use machine::MachineRows;
pub(super) use machine::{list_sandbox, read_sandbox_file, refresh_machine_plans, MachinePlans};
pub(super) use member_start::{retry_start, start_in_cloud};
use member_start::{Start, START_TIMEOUT};
use moving::MoveMark;
pub(super) use new_session::new_session;
pub(super) use owners::archive_refusal;
use owners::foreign_owner;
#[cfg(test)]
use owners::refusal_for;
pub(super) use placement::{
    handle_set_placement, handle_setup, on_archive, refresh_reach, remember_destination,
};
pub(super) use plan_push::on_auth_change;
use publish::start_publisher;
pub(super) use publish::{mark_saved_agents, start};
pub(super) use replace::handle_machine_ask;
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
    /// Old cloud completions that must resume locally, not settle their tasks.
    fallback_turns: Mutex<HashSet<AgentId>>,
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

    /// `agent`'s move is over, done or not. The loop lets it take work
    /// again and starts what it queued meanwhile, where it runs now; with
    /// no loop listening it is let go here.
    fn end_move(&self, agent: AgentId) {
        if !self.tell_loop(Ended::Move(agent)) {
            self.moving.lock().remove(&agent);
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
        self.is_moving(agent) || self.machine_of(agent).is_some() || self.awaiting_connection(agent)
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
            Ended::Move(agent) | Ended::Restored(agent) => {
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

<<<<<<< upstream
/// Why `agent` takes no work, `/new` or move from here: it was spawned
/// on cloud agent `root`'s machine, whose node writes its record.
fn spawned_on_machine(state: &LoopState<'_>, agent: AgentId, root: AgentId) -> String {
    let registry = lock(&state.hub.registry);
    let short = |id: AgentId| {
        registry.find(id).map_or_else(
            || id.to_hex()[..8].to_string(),
            |found| found.code.clone().unwrap_or_else(|| found.name.clone()),
        )
    };
    let (name, root) = (short(agent), short(root));
    format!(
        "{name} runs on {root}'s cloud machine: ask {root} to continue it, or bring {root} back (/local) to continue it here."
    )
=======
/// Build the hub if a boxd key is set now, attach it to the agent host
/// and start the HOST publisher, showing on `boot` what it waits on.
async fn ensure_hub(
    state: &mut LoopState<'_>,
    boot: &BootReporter,
) -> Result<Arc<CloudHub>, String> {
    if let Some(hub) = state.cloud.hub() {
        return Ok(hub);
    }
    let config = boot
        .wait(
            BootStage::Connect,
            "reading the cloud settings",
            None,
            // The panel's stored key over the environment's (blocking IO).
            tokio::task::spawn_blocking(|| {
                aura_config::CloudConfig::reload().map(crate::integrations::cloud::cloud_config)
            }),
        )
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())?;
    if !config.is_configured() {
        return Err(aura_config::MISSING_CREDENTIAL_NOTICE.to_string());
    }
    let store = state
        .cloud
        .store
        .clone()
        .ok_or_else(|| "cloud agents need the main store".to_string())?;
    let hub = CloudHub::from_config(config, store, cloud_home()).map_err(|err| err.to_string())?;
    attach_app(state, &hub);
    // Machines' commits credit the user, once their account is known.
    if let Some(integrations) = crate::integrations::get() {
        integrations.attach_cloud_hub(&hub);
    }
    follow::bring_back_archived(state, &hub).await;
    let keep: HashSet<String> = lock(&state.hub.registry)
        .agents()
        .iter()
        .filter(|agent| !agent.archived && !agent.removed)
        .map(|agent| agent.agent_id().to_hex())
        .collect();
    hub.start_reported(&keep, boot).await;
    // Reaches live on the hub only: what members mail goes through the
    // inbox from the start.
    crate::event_loop::inbox::refresh_reach(&state.hub, &hub).await;
    *state.cloud.shared.hub.lock() = Some(Arc::clone(&hub));
    state
        .processes
        .set_remote(Arc::new(MachineRows(Arc::downgrade(&hub))));
    follow::follow_unfinished(state, &hub).await;
    start_publisher(state);
    Ok(hub)
}

/// Give a new `hub` what it shares with the app: the agent host, the
/// inbox members' requests from their machines are filed in, the session
/// checkpoints, the record observer, the trace store, the current owner
/// and the users' plan credentials.
fn attach_app(state: &LoopState<'_>, hub: &Arc<CloudHub>) {
    crate::event_loop::factory::runner::attach_cloud(hub);
    crate::event_loop::checkpoints::attach_cloud(&state.hub, hub);
    if let Some(agents) = &state.hub.agents {
        hub.attach_host(agents.host());
    }
    hub.attach_desk(Arc::new(crate::event_loop::inbox::MachineMail(
        Arc::downgrade(&state.hub),
    )));
    if let Some(checkpoints) = &state.hub.factory.checkpoints {
        hub.attach_sessions(checkpoints.clone());
    }
    if let Some(observer) = &state.hub.factory.record_observer {
        hub.attach_observer(Arc::clone(observer));
    }
    if let Some(traces) = state.hub.traces.store() {
        hub.attach_traces(traces);
    }
    hub.set_current_owner(state.auth.owner());
    let tools = super::channels::surface::ChannelHubTools::new(&state.hub, Arc::downgrade(hub));
    hub.set_app_tools(Arc::new(tools));
    plan_push::attach(&state.auth, hub);
}

/// The hub, started if need be. With a `console`, it shows at once, the
/// start as its first stage with each machine taken back.
async fn connect(
    state: &mut LoopState<'_>,
    console: Option<&BootConsoleUi>,
) -> Result<Arc<CloudHub>, String> {
    let Some(console) = console else {
        return ensure_hub(state, &BootReporter::none()).await;
    };
    console.begin().await;
    if let Some(hub) = state.cloud.hub() {
        return Ok(hub);
    }
    let (boot, events) = BootReporter::channel();
    let shown = console.pump(events);
    let hub = console
        .within(boot.run(BootStage::Connect, ensure_hub(state, &boot)))
        .await;
    drop(boot);
    let _ = shown.await;
    hub
>>>>>>> feature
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
