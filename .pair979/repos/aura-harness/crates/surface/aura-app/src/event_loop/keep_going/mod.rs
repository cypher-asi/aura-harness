//! The keep-going sweep: once a minute, find each channel's coordinator
//! left free while open todos have nobody on them, and ask it to start
//! them, so a channel's work doesn't sit until the user types.
//!
//! A todo is unstarted when it can start now ([`startable`]: it waits
//! neither on the user nor on another open todo) and no member owes the
//! coordinator a report for it ([`Inbox::owed_todos`]). What other members
//! are doing doesn't matter: one member's long job never holds back a todo
//! nobody is on.
//!
//! A coordinator seen free with unstarted todos on [`ASK_AFTER`] sweeps in
//! a row gets a harness notice listing them. It is asked at most [`ASKS`]
//! times while its todos and the reports owed for them stay as they were;
//! then its channel is told once, in a post that runs no model, and the
//! sweep waits for something to change.
//!
//! # Invariants
//!
//! * A coordinator that is working, starting, moving or has work queued,
//!   that the user stopped to carry on, or that is held, is never asked.
//! * A coordinator nobody has worked with for [`STALE`] is left alone:
//!   its channel was set aside, not stalled.
//! * `AURA_KEEP_GOING=0` turns the sweep off.
//!
//! [`Inbox::owed_todos`]: super::inbox::Inbox::owed_todos

mod words;

#[cfg(test)]
mod tests;

use super::notices::{handle_notice, Notice};
use super::subagents::{lock, LiveState};
use super::LoopState;
use crate::session_checkpoint::SessionCheckpoint;
use aura_core_types::time::now_ms;
use aura_core_types::AgentId;
use aura_exec_tools::todo::{startable, TodoItem};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tracing::{info, warn};

/// Sweeps in a row a coordinator is seen free with unstarted todos before
/// it is asked: past the merge queue's two-minute window for landing
/// notices, so the sweep doesn't race one on its way.
const ASK_AFTER: u8 = 3;

/// Asks while its todos and the reports owed for them stay as they were.
const ASKS: u8 = 2;

/// How long since a coordinator last worked before the sweep leaves its
/// channel alone.
const STALE: Duration = Duration::from_secs(24 * 60 * 60);

/// What the sweep keeps of each coordinator.
#[derive(Debug, Default)]
pub(crate) struct KeepGoing {
    watched: Mutex<HashMap<AgentId, Watch>>,
}

#[derive(Debug, Default, Clone)]
struct Watch {
    /// Sweeps in a row it was seen free with unstarted todos
    quiet: u8,
    /// Its open todos and the reports owed for them when last seen
    /// ([`words::marker`])
    marker: u64,
    /// Asks since `marker` last changed
    asks: u8,
    /// Whether its channel was told since `marker` last changed
    told: bool,
    /// When it last worked (ms): seen at work, else as its session was
    /// last saved
    active_ms: u64,
    /// Its saved todos, read while its session isn't open, until it works
    /// again
    saved: Option<Vec<TodoItem>>,
}

/// What the sweep does about a coordinator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Wait,
    Ask,
    Tell,
}

impl KeepGoing {
    /// `coordinator` is at work at `now`: its saved todos may change.
    fn busy(&self, coordinator: AgentId, now: u64) {
        let mut watched = lock(&self.watched);
        let watch = watched.entry(coordinator).or_default();
        watch.quiet = 0;
        watch.active_ms = now;
        watch.saved = None;
    }

    fn watch(&self, coordinator: AgentId) -> Option<Watch> {
        lock(&self.watched).get(&coordinator).cloned()
    }

    /// Keep what `coordinator` saved, `None` when nothing, read at `now`.
    /// A first look takes when it last worked from it.
    fn read(&self, coordinator: AgentId, saved: Option<SessionCheckpoint>, now: u64) {
        let mut watched = lock(&self.watched);
        let watch = watched.entry(coordinator).or_insert_with(|| Watch {
            active_ms: saved.as_ref().map_or(now, |saved| saved.updated_ms),
            ..Watch::default()
        });
        watch.saved = Some(saved.map_or_else(Vec::new, |saved| saved.todos));
    }

    /// Note `coordinator` seen free at `now`, with its todos and the
    /// reports owed for them as `marker`, and some todo nobody is on
    /// (`unstarted`); what to do about it.
    fn seen(&self, coordinator: AgentId, marker: u64, unstarted: bool, now: u64) -> Step {
        let mut watched = lock(&self.watched);
        let watch = watched.entry(coordinator).or_insert_with(|| Watch {
            active_ms: now,
            ..Watch::default()
        });
        if watch.marker != marker {
            watch.marker = marker;
            watch.asks = 0;
            watch.told = false;
        }
        let stale = now.saturating_sub(watch.active_ms) > millis(STALE);
        if !unstarted || stale {
            watch.quiet = 0;
            return Step::Wait;
        }
        watch.quiet = watch.quiet.saturating_add(1);
        if watch.quiet < ASK_AFTER {
            return Step::Wait;
        }
        watch.quiet = 0;
        if watch.asks < ASKS {
            watch.asks += 1;
            Step::Ask
        } else if !watch.told {
            watch.told = true;
            Step::Tell
        } else {
            Step::Wait
        }
    }

    /// Forget the coordinators not in `live`.
    fn keep(&self, live: &HashSet<AgentId>) {
        lock(&self.watched).retain(|agent, _| live.contains(agent));
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Whether the sweep is on: `AURA_KEEP_GOING=0` turns it off.
fn enabled() -> bool {
    std::env::var("AURA_KEEP_GOING")
        .ok()
        .is_none_or(|value| value.trim() != "0")
}

/// One sweep over the coordinators of the channels that aren't archived.
pub(super) async fn sweep(state: &mut LoopState<'_>) {
    if !enabled() {
        return;
    }
    let coordinators = live_coordinators(state).await;
    let live: HashSet<AgentId> = coordinators.iter().map(|(_, agent)| *agent).collect();
    state.hub.coordinated.keep_going.keep(&live);
    for (channel_id, coordinator) in coordinators {
        check(state, &channel_id, coordinator).await;
    }
}

/// Each channel that isn't archived, with its coordinator.
async fn live_coordinators(state: &LoopState<'_>) -> Vec<(String, AgentId)> {
    let Some(store) = state.hub.channels.clone() else {
        return Vec::new();
    };
    match tokio::task::spawn_blocking(move || store.list()).await {
        Ok(Ok(channels)) => channels
            .into_iter()
            .filter(|channel| !channel.archived)
            .map(|channel| (channel.id, channel.coordinator))
            .collect(),
        Ok(Err(error)) => {
            warn!(%error, "Keep-going sweep: could not list the channels");
            Vec::new()
        }
        Err(error) => {
            warn!(%error, "Keep-going sweep: the channel list task failed");
            Vec::new()
        }
    }
}

/// Look at `coordinator` of channel `channel_id`, and ask it to start the
/// todos nobody is on, or tell the channel, when it is time to.
async fn check(state: &mut LoopState<'_>, channel_id: &str, coordinator: AgentId) {
    let hub = Arc::clone(&state.hub);
    let desk = &hub.coordinated.keep_going;
    let now = now_ms();
    if !is_free(state, coordinator) {
        desk.busy(coordinator, now);
        return;
    }
    let todos = todos_of(state, desk, coordinator).await;
    let owed = hub.inbox.owed_todos(coordinator);
    let unstarted: Vec<&TodoItem> = startable(&todos)
        .filter(|todo| !owed.contains_key(&todo.id))
        .collect();
    let marker = words::marker(&todos, &owed);
    match desk.seen(coordinator, marker, !unstarted.is_empty(), now) {
        Step::Wait => {}
        Step::Ask => ask(state, coordinator, &unstarted).await,
        Step::Tell => tell(state, channel_id, coordinator, &unstarted).await,
    }
}

/// Whether `coordinator` may be asked: nothing running, starting, moving
/// or queued (gathered messages wait in its queue), not stopped by the
/// user to carry on, and not held.
fn is_free(state: &LoopState<'_>, coordinator: AgentId) -> bool {
    let hub = &state.hub;
    super::stalls::is_idle(state, coordinator)
        && state.queued.len(coordinator) == 0
        && !hub.inbox.is_parked(coordinator)
        && !hub.recovery.is_held(coordinator)
        && !matches!(
            hub.live_state(coordinator),
            LiveState::SignIn(_) | LiveState::PlanLimit(_)
        )
}

/// The todos of the free `coordinator`: its open session's, else those it
/// saved. What it saved is read on the first look, which learns when it
/// last worked, and again only after it worked.
async fn todos_of(state: &LoopState<'_>, desk: &KeepGoing, coordinator: AgentId) -> Vec<TodoItem> {
    let open = state
        .idle
        .get(&coordinator)
        .map(|session| session.todos.clone());
    let watch = desk.watch(coordinator);
    if watch.is_none_or(|watch| open.is_none() && watch.saved.is_none()) {
        let saved = load_saved(state, coordinator).await;
        desk.read(coordinator, saved, now_ms());
    }
    open.or_else(|| desk.watch(coordinator)?.saved)
        .unwrap_or_default()
}

/// The session `coordinator` last saved, if any.
async fn load_saved(state: &LoopState<'_>, coordinator: AgentId) -> Option<SessionCheckpoint> {
    let checkpoints = state.hub.factory.checkpoints.clone()?;
    tokio::task::spawn_blocking(move || checkpoints.load_current(coordinator))
        .await
        .ok()
        .flatten()
}

/// Ask `coordinator` to start `unstarted`, which nobody is on.
async fn ask(state: &mut LoopState<'_>, coordinator: AgentId, unstarted: &[&TodoItem]) {
    info!(
        %coordinator,
        unstarted = unstarted.len(),
        "Keep-going sweep: open todos nobody is on; asking the coordinator to start them"
    );
    let notice = Notice {
        to: coordinator,
        shown: words::shown(unstarted.len()),
        prompt: words::ask(unstarted),
        inbox: None,
        topic: None,
        urgent: false,
    };
    handle_notice(state, notice).await;
}

/// Tell channel `channel_id` that asking `coordinator` didn't start
/// `unstarted`, in a post that runs no model.
async fn tell(
    state: &LoopState<'_>,
    channel_id: &str,
    coordinator: AgentId,
    unstarted: &[&TodoItem],
) {
    warn!(
        %coordinator,
        unstarted = unstarted.len(),
        "Keep-going sweep: asking did not start the todos; telling the channel"
    );
    super::channels::post_note(
        &state.hub,
        state.commands,
        channel_id,
        (coordinator, Vec::new()),
        words::post(unstarted),
    )
    .await;
}
