//! A coordinator's messages from agents and the harness, gathered into
//! one turn.
//!
//! Each turn of a coordinator reads its whole conversation again, so a
//! burst of replies and notices (members finishing about the same time,
//! the merge queue ending a batch) cost a turn each. Instead a message
//! for an idle coordinator waits in its queue for [`GATHER`], and what
//! waits there when a turn starts goes in as one message
//! ([`take_next`]).
//!
//! # Invariants
//!
//! * Only messages that carry on the coordinator's work wait and merge:
//!   from its members, and from the harness. The user's messages,
//!   commands, builds and new assignments start as they always did.
//! * What waits sits in the agent's queue, where its chat shows it and
//!   the inbox saves it.
//! * Queued work starts only on an idle agent: a window that ends while
//!   the agent runs leaves its queue to the end of that turn.
//! * A window of zero (most tests) holds nothing.

use super::subagents::lock;
use super::turns::{Prompt, Request, Work};
use super::LoopState;
use aura_core_types::AgentId;
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tracing::info;

/// How long a message for an idle coordinator waits for others.
pub(crate) const GATHER: Duration = Duration::from_secs(20);

/// The coordinators' open windows.
#[derive(Debug, Default)]
pub(crate) struct Gathering {
    window: Mutex<Duration>,
    /// When each open window ends
    ends: Mutex<HashMap<AgentId, Instant>>,
    wake: Notify,
}

impl Gathering {
    /// Windows of `window`.
    pub(crate) fn every(window: Duration) -> Self {
        Self {
            window: Mutex::new(window),
            ..Self::default()
        }
    }

    /// Windows of `window` from now on.
    #[cfg(test)]
    pub(crate) fn set_window(&self, window: Duration) {
        *lock(&self.window) = window;
    }

    /// Whether a message for `agent` waits: it does while a window is
    /// open, and the first opens one. Without a window it never does.
    fn hold(&self, agent: AgentId) -> bool {
        let window = *lock(&self.window);
        if window.is_zero() {
            return false;
        }
        let mut ends = lock(&self.ends);
        if let Entry::Vacant(slot) = ends.entry(agent) {
            slot.insert(Instant::now() + window);
            self.wake.notify_one();
        }
        true
    }

    /// Resolves once a window is over. The loop then calls
    /// [`Self::take_due`].
    pub(crate) async fn due(&self) {
        loop {
            let first_end = lock(&self.ends).values().min().copied();
            let Some(end) = first_end else {
                self.wake.notified().await;
                continue;
            };
            tokio::select! {
                () = tokio::time::sleep_until(end.into()) => return,
                () = self.wake.notified() => {}
            }
        }
    }

    /// The agents whose windows are over, those windows closed.
    pub(crate) fn take_due(&self) -> Vec<AgentId> {
        let now = Instant::now();
        let mut ends = lock(&self.ends);
        let due: Vec<AgentId> = ends
            .iter()
            .filter(|(_, end)| **end <= now)
            .map(|(agent, _)| *agent)
            .collect();
        for agent in &due {
            ends.remove(agent);
        }
        due
    }
}

/// Whether `work` for `agent` waits in its queue for more: `agent` is a
/// coordinator with no turn running, and `work` a message that carries
/// on its work.
pub(super) fn holds(state: &LoopState<'_>, agent: AgentId, work: &Work) -> bool {
    merged_text(work).is_some()
        && !state.hub.is_running(agent)
        && !state.cloud.is_running(agent)
        && super::channels::is_coordinator_agent(&state.hub, agent)
        && state.hub.loop_work.gather.hold(agent)
}

/// A window is over: start what waits for each of its coordinators that
/// has no turn running.
pub(super) async fn start_due(state: &mut LoopState<'_>) {
    for agent in state.hub.loop_work.gather.take_due() {
        if !state.hub.is_running(agent) {
            super::delivery::start_next(state, agent).await;
        }
    }
}

/// Take the work `agent` starts next from its queue: the oldest, with,
/// for a coordinator, the messages that carry on its work right behind
/// it merged into it.
pub(super) fn take_next(state: &mut LoopState<'_>, agent: AgentId) -> Option<Work> {
    let first = state.queued.pop_front(agent)?;
    let Some(mut text) = merged_text(&first) else {
        return Some(first);
    };
    if !super::channels::is_coordinator_agent(&state.hub, agent) {
        return Some(first);
    }
    let mut merged = 1;
    while let Some(next) = state.queued.front(agent).and_then(merged_text) {
        state.queued.pop_front(agent);
        text.push_str("\n\n");
        text.push_str(&next);
        merged += 1;
    }
    if merged == 1 {
        return Some(first);
    }
    info!(%agent, merged, "Merged queued messages into one turn");
    Some(Work::Prompt {
        prompt: Prompt::notice(text),
        shown: false,
    })
}

/// The text of `work` when it may wait and merge: a message that
/// carries on the agent's work, with nothing but its text.
fn merged_text(work: &Work) -> Option<String> {
    let Work::Prompt { prompt, .. } = work else {
        return None;
    };
    let carries_on = !prompt.mentions
        && prompt.images.is_empty()
        && prompt.request == Request::Resume
        && prompt.preamble.is_none();
    carries_on.then(|| prompt.text.clone())
}
