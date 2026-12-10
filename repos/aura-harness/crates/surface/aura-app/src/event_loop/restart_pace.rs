//! Bringing agents back one at a time after a restart, or after the
//! cloud reconnects: the cloud turns followed again on their machines,
//! the turns the quit cut short, the agents that still owe reports and
//! the restored queues. Each loads a session, a kernel and its first
//! model call, or wakes a machine; all of them at once could take down
//! the computer they load on.
//!
//! What would start them is queued here ([`Entry`]) instead, in the
//! order it would have started, and the loop starts the next one only
//! once the one before has loaded ([`RestartPace::loaded`]): its turn's
//! first event came, or its turn, move or start ended. One that hasn't
//! loaded within [`LOAD_TIMEOUT`] stops holding up the rest.
//!
//! # Invariants
//!
//! * At most one entry loads at a time while paced. Unpaced (most
//!   tests), every entry starts at once, in order, as before.
//! * An entry that starts nothing (skipped, queued behind its agent's
//!   own work, a session that couldn't open) doesn't wait: the next one
//!   starts straight after it.
//! * Work the user sends never waits here: it starts its agent at once,
//!   and that agent's entry finds it busy when its turn comes.
//! * A followed turn the user stopped while it waited goes next, loading
//!   or not: only reaching its machine stops it there.

use super::LoopState;
use crate::cloud::hub::TurnMark;
use aura_core_types::AgentId;
use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::warn;

/// Longest one agent may take to load before the next one starts anyway.
/// A sleeping cloud machine can take a few minutes to wake.
pub(crate) const LOAD_TIMEOUT: Duration = Duration::from_secs(3 * 60);

/// What brings one agent back.
pub(crate) enum Entry {
    /// Follow the cloud turn `mark` an earlier run asked for, counted as
    /// running from when it was queued ([`super::cloud`]); `cancel` stops it
    Follow {
        agent: AgentId,
        mark: TurnMark,
        cancel: CancellationToken,
    },
    /// Carry on the turn the quit cut short
    CutShort(AgentId),
    /// Carry on the reports the agent still owes
    Owing(AgentId),
    /// Start the restored queues of these agents, and of any agent with
    /// work queued by the time this entry comes up
    Queues(Vec<AgentId>),
    /// Start the agent's queued work
    Queue(AgentId),
}

/// The agents waiting to be brought back, and the one loading.
#[derive(Debug, Default)]
pub(crate) struct RestartPace {
    state: Mutex<Paced>,
    wake: Notify,
}

#[derive(Default)]
struct Paced {
    paced: bool,
    /// [`LOAD_TIMEOUT`] when unset
    timeout: Option<Duration>,
    entries: VecDeque<Entry>,
    /// The agent loading, and since when
    loading: Option<(AgentId, Instant)>,
}

impl std::fmt::Debug for Paced {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Paced")
            .field("paced", &self.paced)
            .field("entries", &self.entries.len())
            .field("loading", &self.loading)
            .finish()
    }
}

impl Entry {
    fn agent(&self) -> Option<AgentId> {
        match self {
            Self::Follow { agent, .. }
            | Self::CutShort(agent)
            | Self::Owing(agent)
            | Self::Queue(agent) => Some(*agent),
            Self::Queues(_) => None,
        }
    }

    /// What stops a followed turn.
    fn stop(&self) -> Option<&CancellationToken> {
        match self {
            Self::Follow { cancel, .. } => Some(cancel),
            _ => None,
        }
    }

    /// Whether it is a followed turn the user stopped.
    fn is_stopped(&self) -> bool {
        self.stop().is_some_and(CancellationToken::is_cancelled)
    }
}

impl RestartPace {
    /// As the app runs it: one agent at a time; in tests, which expect
    /// every agent back at once, not paced.
    pub(crate) fn paced() -> Self {
        let pace = Self::default();
        pace.set_paced(!cfg!(test));
        pace
    }

    fn state(&self) -> std::sync::MutexGuard<'_, Paced> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Bring agents back one at a time when `paced`, else all at once.
    pub(crate) fn set_paced(&self, paced: bool) {
        self.state().paced = paced;
    }

    /// Whether agents come back one at a time.
    pub(crate) fn is_paced(&self) -> bool {
        self.state().paced
    }

    /// Wait `timeout` at most for an agent to load.
    #[cfg(test)]
    pub(crate) fn set_timeout(&self, timeout: Duration) {
        self.state().timeout = Some(timeout);
        self.wake.notify_one();
    }

    /// Queue `entry` after those waiting.
    pub(crate) fn push(&self, entry: Entry) {
        self.state().entries.push_back(entry);
        self.wake.notify_one();
    }

    /// Queue `entries` ahead of those waiting, in their order.
    fn push_front(&self, entries: Vec<Entry>) {
        let mut state = self.state();
        for entry in entries.into_iter().rev() {
            state.entries.push_front(entry);
        }
        self.wake.notify_one();
    }

    /// `agent` loaded, or its work ended: the next one may start. Nothing
    /// for an agent that isn't the one loading.
    pub(crate) fn loaded(&self, agent: AgentId) {
        let mut state = self.state();
        if state.loading.is_some_and(|(loading, _)| loading == agent) {
            state.loading = None;
            drop(state);
            self.wake.notify_one();
        }
    }

    /// The agent loading, if any.
    #[cfg(test)]
    pub(crate) fn loading(&self) -> Option<AgentId> {
        self.state().loading.map(|(agent, _)| agent)
    }

    /// How many entries wait.
    #[cfg(test)]
    pub(crate) fn waiting(&self) -> usize {
        self.state().entries.len()
    }

    /// Resolves once the next entry may start: none loads and one waits,
    /// the one loading took longer than its timeout, or a followed turn
    /// waiting was stopped. The loop then calls [`start_next`].
    pub(crate) async fn due(&self) {
        loop {
            let (deadline, stops) = {
                let state = self.state();
                if state.entries.iter().any(Entry::is_stopped) {
                    return;
                }
                let deadline = match state.loading {
                    Some((_, since)) => Some(since + state.timeout.unwrap_or(LOAD_TIMEOUT)),
                    None if !state.entries.is_empty() => return,
                    None => None,
                };
                let stops: Vec<CancellationToken> = state
                    .entries
                    .iter()
                    .filter_map(Entry::stop)
                    .cloned()
                    .collect();
                (deadline, stops)
            };
            tokio::select! {
                () = until(deadline) => return,
                () = any_stopped(stops) => return,
                () = self.wake.notified() => {}
            }
        }
    }

    /// The next entry to start, unless an agent still loads within its
    /// timeout: a stopped followed turn first, whatever loads.
    fn take_next(&self) -> Option<Entry> {
        let mut state = self.state();
        if let Some(at) = state.entries.iter().position(Entry::is_stopped) {
            return state.entries.remove(at);
        }
        if let Some((agent, since)) = state.loading {
            let timeout = state.timeout.unwrap_or(LOAD_TIMEOUT);
            if since.elapsed() < timeout {
                return None;
            }
            warn!(%agent, ?timeout, "An agent brought back after a restart hasn't loaded yet; starting the next one");
            state.loading = None;
        }
        state.entries.pop_front()
    }

    /// `agent` started loading, when paced.
    fn begin_loading(&self, agent: AgentId) {
        let mut state = self.state();
        if state.paced {
            state.loading = Some((agent, Instant::now()));
        }
    }
}

/// Resolves at `deadline`; never without one.
async fn until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

/// Resolves once any of `stops` is cancelled; never without any.
async fn any_stopped(stops: Vec<CancellationToken>) {
    if stops.is_empty() {
        return std::future::pending().await;
    }
    futures_util::future::select_all(
        stops
            .into_iter()
            .map(|stop| Box::pin(stop.cancelled_owned())),
    )
    .await;
}

/// Start the entries that may start now: while paced, until one loads;
/// unpaced, all of them.
pub(in crate::event_loop) async fn start_next(state: &mut LoopState<'_>) {
    while let Some(entry) = state.hub.restart_pace.take_next() {
        let Some(agent) = entry.agent() else {
            if let Entry::Queues(agents) = entry {
                let entries = super::inbox::restored_queues(state, agents)
                    .into_iter()
                    .map(Entry::Queue)
                    .collect();
                state.hub.restart_pace.push_front(entries);
            }
            continue;
        };
        // Loading from before it starts: its first event may come from
        // its own task before the start returns. A stopped turn only ends,
        // so the agent loading meanwhile keeps the next one waiting.
        if !entry.is_stopped() {
            state.hub.restart_pace.begin_loading(agent);
        }
        let was_busy = is_busy(state, agent);
        let follows = matches!(entry, Entry::Follow { .. });
        match entry {
            Entry::Follow {
                agent,
                mark,
                cancel,
            } => super::cloud::follow::start_followed(state, agent, mark, cancel).await,
            Entry::CutShort(agent) => super::inbox::start_cut_short(state, agent).await,
            Entry::Owing(agent) => super::inbox::start_owing(state, agent).await,
            Entry::Queue(agent) => {
                if !was_busy {
                    super::start_next(state, agent).await;
                }
                super::hud::send_queued(state, agent).await;
            }
            Entry::Queues(_) => {}
        }
        // A followed turn counted as running from when it was queued.
        if !follows && (was_busy || !loads(state, agent)) {
            state.hub.restart_pace.loaded(agent);
        }
    }
}

/// Whether `agent` has work under way that loads: a turn here or in the
/// cloud, a move, or a start on a cloud machine.
fn loads(state: &LoopState<'_>, agent: AgentId) -> bool {
    is_busy(state, agent) || state.hub.status.is_starting(agent)
}

/// Whether `agent` has work running, here or in the cloud, or moves.
pub(in crate::event_loop) fn is_busy(state: &LoopState<'_>, agent: AgentId) -> bool {
    state.hub.is_running(agent) || state.cloud.is_running(agent) || state.cloud.is_moving(agent)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(n: u8) -> AgentId {
        AgentId::new([n; 32])
    }

    /// Paced, waiting `timeout` at most for an agent to load.
    fn paced(timeout: Duration) -> RestartPace {
        let pace = RestartPace::default();
        pace.set_paced(true);
        pace.set_timeout(timeout);
        pace
    }

    /// A followed turn of agent `n`, and what stops it.
    fn follow(n: u8) -> (Entry, CancellationToken) {
        let cancel = CancellationToken::new();
        let mark = TurnMark {
            run_id: "run-1".into(),
            started_ms: 0,
            head: 0,
            label: "Followed".into(),
            model: None,
            titled: false,
        };
        let entry = Entry::Follow {
            agent: agent(n),
            mark,
            cancel: cancel.clone(),
        };
        (entry, cancel)
    }

    /// The agent of the next entry, loading from now as [`start_next`]
    /// has it.
    fn start(pace: &RestartPace) -> Option<AgentId> {
        let entry = pace.take_next()?;
        let agent = entry.agent()?;
        if !entry.is_stopped() {
            pace.begin_loading(agent);
        }
        Some(agent)
    }

    #[tokio::test(start_paused = true)]
    async fn the_next_agent_starts_only_once_the_one_before_has_loaded() {
        let pace = paced(LOAD_TIMEOUT);
        pace.push(Entry::CutShort(agent(1)));
        pace.push(Entry::Queue(agent(2)));
        assert_eq!(start(&pace), Some(agent(1)));
        assert!(pace.take_next().is_none(), "the second waits");
        pace.loaded(agent(2));
        assert_eq!(pace.loading(), Some(agent(1)), "only its own load counts");
        let still = tokio::time::timeout(Duration::from_secs(60), pace.due()).await;
        assert!(still.is_err(), "not due while it loads");

        pace.loaded(agent(1));
        tokio::time::timeout(Duration::from_secs(1), pace.due())
            .await
            .expect("due once it loaded");
        assert_eq!(start(&pace), Some(agent(2)));
        assert_eq!(pace.waiting(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn an_agent_that_never_loads_holds_the_next_only_until_its_timeout() {
        let pace = paced(Duration::from_secs(30));
        pace.push(Entry::Owing(agent(1)));
        pace.push(Entry::Owing(agent(2)));
        assert_eq!(start(&pace), Some(agent(1)));
        let early = tokio::time::timeout(Duration::from_secs(29), pace.due()).await;
        assert!(early.is_err(), "within its timeout");
        tokio::time::timeout(Duration::from_secs(2), pace.due())
            .await
            .expect("due at its timeout");
        assert_eq!(start(&pace), Some(agent(2)));
        assert_eq!(pace.loading(), Some(agent(2)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_followed_turn_stopped_while_it_waits_goes_next_whatever_loads() {
        let pace = paced(LOAD_TIMEOUT);
        let (followed, stop) = follow(3);
        pace.push(Entry::CutShort(agent(1)));
        pace.push(Entry::Queue(agent(2)));
        pace.push(followed);
        assert_eq!(start(&pace), Some(agent(1)));

        let due = pace.due();
        tokio::pin!(due);
        let waiting = tokio::time::timeout(Duration::from_secs(10), &mut due).await;
        assert!(waiting.is_err(), "nothing is due while the first loads");
        stop.cancel();
        tokio::time::timeout(Duration::from_secs(1), &mut due)
            .await
            .expect("due once it was stopped");
        assert_eq!(start(&pace), Some(agent(3)), "ahead of the second");
        assert_eq!(pace.loading(), Some(agent(1)), "the first still loads");
        assert!(pace.take_next().is_none(), "the second still waits");
    }

    #[test]
    fn unpaced_every_agent_starts_at_once_in_order() {
        let pace = RestartPace::default();
        for n in 1..=3 {
            pace.push(Entry::CutShort(agent(n)));
        }
        let started: Vec<_> = std::iter::from_fn(|| start(&pace)).collect();
        assert_eq!(started, [agent(1), agent(2), agent(3)]);
        assert_eq!(pace.loading(), None);
    }
}
