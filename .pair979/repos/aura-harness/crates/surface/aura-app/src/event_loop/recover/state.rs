//! What the recovery holds, as plain state over times in milliseconds,
//! so every rule here is tested without a clock.
//!
//! # Invariants
//!
//! - An agent is held at most once: for a sign-in, a turn retry, or a
//!   cloud start retry ([`Hold`]).
//! - Every timed retry is capped ([`MAX_TURN_RETRIES`], [`MAX_START_RETRIES`],
//!   [`MAX_BLOCKED_START_RETRIES`] quick ones, then [`SLOW_RETRIES`] each
//!   [`SLOW_RETRY_MS`] apart, so an outage of a night is waited out);
//!   past the cap the caller fails the agent as before. A start the cloud
//!   build failed isn't tried at all until that build changes, so it
//!   waits without a cap. Access refusals wait for an explicit retry.
//! - A sign-in pause ends once it is cleared (a model call worked, or the
//!   user signed in) and its cooldown is over. The cooldown is 0 for an
//!   agent's first pause, then 2 minutes doubling up to 30 for each pause
//!   straight after a resume, so a token that stays revoked costs one
//!   call per cooldown. With every agent paused no call would clear it,
//!   so it is also probed: let go after [`SIGN_IN_PROBE_MS`] or its
//!   cooldown, whichever is longer.
//! - A plan hold whose error names its reset ends then, or on a sign-in:
//!   another agent's call working says nothing of this agent's account.
//!   One naming none ends once any model call works, or on a sign-in, or
//!   is probed after [`PLAN_PROBE_MS`].
//! - [`Recovery::take_due`] lets go of at most one probe at a time: one
//!   call that works clears every other pause.
//! - A sign-in fix lets one agent waiting for a sign-in go, the canary
//!   ([`Recovery::start_canary`]); the others wait for one of its calls
//!   to work. So a token still refused costs one call, not one per
//!   member.
//! - Holds come due in waves of at most [`Recovery::wave`]
//!   ([`Recovery::take_wave`]), so a sign-in that works again doesn't
//!   start every waiting member at the same instant.

use aura_core_types::AgentId;
use std::collections::HashMap;
use std::sync::atomic::AtomicUsize;
use std::sync::Mutex;
use std::time::Duration;

mod hold;
mod reset;
mod wave;

pub(crate) use hold::Hold;
pub(crate) use reset::reset_in;

/// Most automatic retries of turns that failed on transient trouble while
/// the agent owes a report, before it fails.
pub(crate) const MAX_TURN_RETRIES: u32 = 3;
/// Most automatic retries of a cloud start that failed for its machine.
pub(crate) const MAX_START_RETRIES: u32 = 3;
/// Most automatic retries of a cloud start its project failed (it didn't
/// build), one every [`BLOCKED_RETRY_MS`].
pub(crate) const MAX_BLOCKED_START_RETRIES: u32 = 6;

const MINUTE_MS: u64 = 60_000;
/// Between retries of a start its project failed: a fix has to land on
/// the merge target first.
pub(crate) const BLOCKED_RETRY_MS: u64 = 10 * MINUTE_MS;
/// The first cooldown of a sign-in pause straight after a resume: about
/// how long a cloud machine takes to pick up a new sign-in.
const SIGN_IN_COOLDOWN_MS: u64 = 2 * MINUTE_MS;
const MAX_SIGN_IN_COOLDOWN_MS: u64 = 30 * MINUTE_MS;
/// Slow retries of a turn or a cloud start after its quick ones.
pub(crate) const SLOW_RETRIES: u32 = 12;
/// Between slow retries.
pub(crate) const SLOW_RETRY_MS: u64 = 30 * MINUTE_MS;
/// The shortest wait before a sign-in pause no call cleared is probed.
pub(crate) const SIGN_IN_PROBE_MS: u64 = 15 * MINUTE_MS;
/// The wait before a plan hold naming no reset is probed.
pub(crate) const PLAN_PROBE_MS: u64 = 30 * MINUTE_MS;
/// Most holds let go at once; the rest wait [`RELEASE_GAP`].
pub(crate) const RELEASE_WAVE: usize = 3;
/// Between two waves of holds let go.
pub(crate) const RELEASE_GAP: Duration = Duration::from_secs(5);
/// How long the others wait on a canary let go, before one of them may
/// be the next: its turn may end on something else than its sign-in.
const CANARY_WINDOW_MS: u64 = 5 * MINUTE_MS;

/// Retry `attempt`'s wait, its first `quick` ones `quick_wait`, the
/// [`SLOW_RETRIES`] after them [`SLOW_RETRY_MS`]; `None` past those.
fn retry_wait(attempt: u32, quick: u32, quick_wait: u64) -> Option<u64> {
    if attempt <= quick {
        Some(quick_wait)
    } else if attempt <= quick + SLOW_RETRIES {
        Some(SLOW_RETRY_MS)
    } else {
        None
    }
}

/// The agents held for recovery and what their retries have used.
#[derive(Debug, Default)]
pub(crate) struct Recovery {
    state: Mutex<State>,
    /// What the sign-in pauses wait on
    pub(crate) renewal: super::Renewal,
    /// Most holds let go at once; 0 lets every due one go
    wave: AtomicUsize,
    /// When the next wave is due, while holds wait for one
    next_wave: Mutex<Option<tokio::time::Instant>>,
    wave_set: tokio::sync::Notify,
}

#[derive(Debug, Default)]
struct State {
    held: HashMap<AgentId, Hold>,
    turn_retries: HashMap<AgentId, u32>,
    start_retries: HashMap<AgentId, u32>,
    /// The cooldown of each agent's last sign-in pause, while no model
    /// call of its own worked since it resumed
    resumed: HashMap<AgentId, u64>,
    /// The agent the others wait on to show a sign-in works again, and
    /// until when they wait on it
    canary: Option<(AgentId, u64)>,
}

/// `MINUTE_MS` doubled for each retry after the first: 1, 2, 4 minutes.
fn backoff(attempt: u32) -> u64 {
    MINUTE_MS << attempt.saturating_sub(1).min(8)
}

impl Recovery {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The cooldown of `agent`'s next sign-in pause: none for its first,
    /// then doubling from [`SIGN_IN_COOLDOWN_MS`] for each one straight
    /// after a resume.
    fn next_cooldown(state: &State, agent: AgentId) -> u64 {
        match state.resumed.get(&agent) {
            None => 0,
            Some(0) => SIGN_IN_COOLDOWN_MS,
            Some(last) => last.saturating_mul(2).min(MAX_SIGN_IN_COOLDOWN_MS),
        }
    }

    /// Hold `agent`, whose model refused its sign-in for `why`, at `now`,
    /// until a sign-in works again.
    pub(crate) fn pause_for_sign_in(&self, agent: AgentId, why: &str, now: u64) {
        let mut state = self.state();
        let cooldown = Self::next_cooldown(&state, agent);
        state.held.insert(
            agent,
            Hold::SignIn {
                why: why.to_string(),
                not_before: now.saturating_add(cooldown),
                cooldown,
                cleared: false,
                probe_at: now.saturating_add(cooldown.max(SIGN_IN_PROBE_MS)),
                since: now,
            },
        );
    }

    /// Make the agent waiting longest for a sign-in the canary at `now`,
    /// the others waiting on it, and let go of its hold: a sign-in fix
    /// tries it first. Returns it and how many others wait on it.
    pub(crate) fn start_canary(&self, now: u64) -> Option<(AgentId, Hold, usize)> {
        let mut state = self.state();
        let first = state
            .held
            .iter()
            .filter_map(|(agent, hold)| match hold {
                Hold::SignIn { since, .. } => Some((*since, agent.to_hex(), *agent)),
                _ => None,
            })
            .min_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)))
            .map(|(_, _, agent)| agent)?;
        wait_on(&mut state, first, now.saturating_add(CANARY_WINDOW_MS));
        let hold = state.held.remove(&first)?;
        let others = state
            .held
            .values()
            .filter(|hold| matches!(hold, Hold::SignIn { .. }))
            .count();
        Some((first, hold, others))
    }

    /// The canary the others wait on at `now`, if any.
    #[cfg(test)]
    pub(crate) fn canary(&self, now: u64) -> Option<AgentId> {
        self.state()
            .canary
            .filter(|(_, until)| now < *until)
            .map(|(canary, _)| canary)
    }

    /// How many agents wait for a sign-in.
    pub(crate) fn sign_in_waits(&self) -> usize {
        self.state()
            .held
            .values()
            .filter(|hold| matches!(hold, Hold::SignIn { .. }))
            .count()
    }

    /// Hold `agent`, whose turn failed on transient trouble `why`, for a
    /// retry. The attempt it is and the wait before it, or `None` past
    /// [`MAX_TURN_RETRIES`] and the [`SLOW_RETRIES`]: then it fails, and
    /// so does its next such turn, until one of its turns works
    /// ([`Self::worked`]).
    pub(crate) fn hold_turn(&self, agent: AgentId, why: &str, now: u64) -> Option<(u32, u64)> {
        let mut state = self.state();
        let used = state.turn_retries.get(&agent).copied().unwrap_or(0);
        let attempt = used + 1;
        let wait = retry_wait(attempt, MAX_TURN_RETRIES, backoff(attempt))?;
        state.turn_retries.insert(agent, attempt);
        let due = now.saturating_add(wait);
        state.held.insert(
            agent,
            Hold::Turn {
                why: why.to_string(),
                attempt,
                due,
            },
        );
        Some((attempt, wait))
    }

    /// Hold `agent`, whose plan or credits ran out (`why`) at `now`, until
    /// the reset `why` names, never sooner. One naming none waits until a
    /// model call works again, or is probed after [`PLAN_PROBE_MS`].
    pub(crate) fn pause_for_plan(&self, agent: AgentId, why: &str, now: u64) {
        let until = reset_in(why).map(|wait| now.saturating_add(wait));
        self.state().held.insert(
            agent,
            Hold::PlanLimit {
                why: why.to_string(),
                until,
                cleared: false,
                probe_at: until.is_none().then(|| now.saturating_add(PLAN_PROBE_MS)),
            },
        );
    }

    /// Hold `agent`, whose cloud start failed because of `why` (its
    /// project's doing when `blocked`), for a retry. The attempt and the
    /// wait before it, or `None` past the cap and the [`SLOW_RETRIES`]:
    /// then it fails, and so does each start after, as before, until one
    /// works ([`Self::started`]).
    pub(crate) fn hold_start(
        &self,
        agent: AgentId,
        why: &str,
        blocked: bool,
        now: u64,
    ) -> Option<(u32, u64)> {
        let mut state = self.state();
        let used = state.start_retries.get(&agent).copied().unwrap_or(0);
        let attempt = used + 1;
        let wait = if blocked {
            retry_wait(attempt, MAX_BLOCKED_START_RETRIES, BLOCKED_RETRY_MS)
        } else {
            retry_wait(attempt, MAX_START_RETRIES, backoff(attempt))
        }?;
        state.start_retries.insert(agent, attempt);
        state.held.insert(
            agent,
            Hold::Start {
                why: why.to_string(),
                due: Some(now.saturating_add(wait)),
            },
        );
        Some((attempt, wait))
    }

    /// Fleet access and ZID refusals need action, not another timed attempt.
    pub(crate) fn hold_for_manual_start(&self, agent: AgentId, why: &str) {
        self.state().held.insert(
            agent,
            Hold::Start {
                why: why.to_string(),
                due: None,
            },
        );
    }

    /// Whether `agent` needs an explicit retry to start in the cloud.
    pub(crate) fn manual_start_wait(&self, agent: AgentId) -> bool {
        matches!(
            self.state().held.get(&agent),
            Some(Hold::Start { due: None, .. })
        )
    }

    /// Hold `agent`, whose cloud start the cloud build failed (`why`),
    /// until that build changes ([`Self::cloud_binary_changed`]). Not a
    /// retry: nothing is tried meanwhile, so there is no cap.
    pub(crate) fn hold_for_cloud_binary(&self, agent: AgentId, why: &str) {
        self.state().held.insert(
            agent,
            Hold::CloudBinary {
                why: why.to_string(),
                changed: false,
            },
        );
    }

    /// Whether any start waits for the cloud build to change.
    pub(crate) fn waits_for_cloud_binary(&self) -> bool {
        self.state()
            .held
            .values()
            .any(|hold| matches!(hold, Hold::CloudBinary { .. }))
    }

    /// Whether `agent`'s start waits for the cloud build to change.
    pub(crate) fn cloud_binary_wait(&self, agent: AgentId) -> bool {
        matches!(
            self.state().held.get(&agent),
            Some(Hold::CloudBinary { .. })
        )
    }

    /// The cloud build changed: every start waiting for it goes on.
    pub(crate) fn cloud_binary_changed(&self) {
        for hold in self.state().held.values_mut() {
            if let Hold::CloudBinary { changed, .. } = hold {
                *changed = true;
            }
        }
    }

    /// A model call of `agent` worked: its sign-in works, and so does
    /// everyone's. Its retries start over, and every sign-in pause and
    /// plan hold naming no reset is cleared.
    pub(crate) fn worked(&self, agent: AgentId) {
        self.worked_at(agent, super::now());
    }

    /// [`Self::worked`] at `now`. While a canary is tried, only its call
    /// working clears the sign-in pauses: another's (a local turn's, or a
    /// machine's that got the new token) says nothing of the machines
    /// still holding the old one.
    pub(crate) fn worked_at(&self, agent: AgentId, now: u64) {
        let mut state = self.state();
        state.turn_retries.remove(&agent);
        state.resumed.remove(&agent);
        let waits = state
            .canary
            .is_some_and(|(canary, until)| canary != agent && now < until);
        if !waits {
            state.canary = None;
            clear_sign_ins(&mut state);
        }
        clear_plan_limits(&mut state, false);
    }

    /// The plan's tokens were renewed: every sign-in pause is cleared.
    pub(crate) fn credentials_renewed(&self) {
        let mut state = self.state();
        state.canary = None;
        clear_sign_ins(&mut state);
    }

    /// The user signed in or linked an account, which may have room:
    /// every sign-in pause and plan hold is cleared.
    pub(crate) fn signed_in(&self) {
        let mut state = self.state();
        state.canary = None;
        clear_sign_ins(&mut state);
        clear_plan_limits(&mut state, true);
    }

    /// The user linked an account, which may have room: every plan hold
    /// is cleared. Sign-in pauses wait for the sign-in fix's canary.
    pub(crate) fn linked_plans(&self) {
        clear_plan_limits(&mut self.state(), true);
    }

    /// `agent`'s cloud start worked, or the user asked for one: its start
    /// retries start over.
    pub(crate) fn started(&self, agent: AgentId) {
        self.state().start_retries.remove(&agent);
    }

    /// How many of `agent`'s start retries are used: which retry a start
    /// retrying is.
    pub(crate) fn start_retries_used(&self, agent: AgentId) -> u32 {
        self.state().start_retries.get(&agent).copied().unwrap_or(0)
    }

    /// Let `agent` go at once, as when the user sends it work: whatever
    /// held it, if anything.
    pub(crate) fn release(&self, agent: AgentId) -> Option<Hold> {
        self.state().held.remove(&agent)
    }

    /// Whether `agent` is held.
    pub(crate) fn is_held(&self, agent: AgentId) -> bool {
        self.state().held.contains_key(&agent)
    }

    /// Whether `agent` is held for a cloud start: a failed one waiting for
    /// its retry, or for the cloud build to change.
    pub(crate) fn start_wait(&self, agent: AgentId) -> bool {
        matches!(
            self.state().held.get(&agent),
            Some(Hold::Start { .. } | Hold::CloudBinary { .. })
        )
    }

    /// Why `agent` waits for a sign-in, while it does.
    pub(crate) fn sign_in_wait(&self, agent: AgentId) -> Option<String> {
        match self.state().held.get(&agent) {
            Some(Hold::SignIn { why, .. }) => Some(why.clone()),
            _ => None,
        }
    }

    /// Why `agent` waits out a plan or credit limit, while it does.
    pub(crate) fn plan_wait(&self, agent: AgentId) -> Option<String> {
        match self.state().held.get(&agent) {
            Some(Hold::PlanLimit { why, .. }) => Some(why.clone()),
            _ => None,
        }
    }

    /// Use up `agent`'s start retries, as failed starts would have: the
    /// tests of what happens past them.
    #[cfg(test)]
    pub(crate) fn exhaust_start_retries(&self, agent: AgentId) {
        self.state().start_retries.insert(
            agent,
            MAX_BLOCKED_START_RETRIES.max(MAX_START_RETRIES) + SLOW_RETRIES,
        );
    }

    /// The agents waiting for a sign-in.
    pub(crate) fn waiting_for_sign_in(&self) -> Vec<AgentId> {
        let state = self.state();
        state
            .held
            .iter()
            .filter(|(_, hold)| matches!(hold, Hold::SignIn { .. }))
            .map(|(agent, _)| *agent)
            .collect()
    }
}

/// Make `canary` the one every other agent waiting for a sign-in waits
/// on, until `until`: their pauses are no longer cleared.
fn wait_on(state: &mut State, canary: AgentId, until: u64) {
    state.canary = Some((canary, until));
    for (agent, hold) in &mut state.held {
        if let Hold::SignIn { cleared, .. } = hold {
            if *agent != canary {
                *cleared = false;
            }
        }
    }
}

fn clear_sign_ins(state: &mut State) {
    for hold in state.held.values_mut() {
        if let Hold::SignIn { cleared, .. } = hold {
            *cleared = true;
        }
    }
}

/// Clear the plan holds naming no reset, or every one when `all`.
fn clear_plan_limits(state: &mut State, all: bool) {
    for hold in state.held.values_mut() {
        if let Hold::PlanLimit { until, cleared, .. } = hold {
            *cleared |= all || until.is_none();
        }
    }
}

#[cfg(test)]
mod tests;
