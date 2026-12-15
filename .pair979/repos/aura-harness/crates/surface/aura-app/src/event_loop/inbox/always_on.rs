//! Coordinators stay on: a channel's coordinator is never left deaf to
//! its members unless the user puts it away.
//!
//! The user's Stop (Esc, the Stop button, the phone's stop) marks its
//! agent stopped ([`Inbox::set_stopped`]). For a member, or any agent
//! outside a channel, that stop lasts: until the user writes to it again
//! or it gets a new assignment, mail for it is dropped and nothing starts
//! it, across restarts too. A coordinator gets no assignments, so the
//! same stop used to leave it deaf to every report, notice and landing
//! until the user typed to it, which looked like the coordinator had shut
//! down.
//!
//! With [`AlwaysOn`] on, the default ([`ENV_SWITCH`]), a Stop on a
//! coordinator stops what it runs now (its turn, its commands, its queue)
//! and no more: once nothing of it runs it takes mail again
//! ([`release_if_idle`], [`release_after_turn`]), so its members' reports
//! and the harness's notices keep it running its channel. Archiving it,
//! or its channel, is how the user puts it away for good.
//!
//! # Invariants
//!
//! * The stop holds while the stopped turn winds down: nothing new goes
//!   into that turn, and mail that comes meanwhile waits in the queue
//!   ([`hold`]) instead of being dropped, to run once the turn ended.
//! * Members and agents outside channels keep the lasting stop.
//! * A coordinator is never restored as stopped ([`restorable`]), so one
//!   an earlier build left deaf comes back after a restart.
//! * With the setting off, coordinators keep the lasting stop as well.

use super::*;
use crate::event_loop::hud;
use std::sync::atomic::{AtomicBool, Ordering};

/// The setting that keeps coordinators on through a Stop. On unless set
/// to `0`, `off`, `false` or `no`.
pub(crate) const ENV_SWITCH: &str = "AURA_COORDINATOR_ALWAYS_ON";

/// Whether coordinators stay on through a Stop, read from [`ENV_SWITCH`]
/// as the hub is made and kept on its [`Inbox`], so tests set it without
/// touching the environment.
pub(crate) struct AlwaysOn(AtomicBool);

impl Default for AlwaysOn {
    fn default() -> Self {
        Self(AtomicBool::new(configured(
            std::env::var(ENV_SWITCH).ok().as_deref(),
        )))
    }
}

impl AlwaysOn {
    /// Whether coordinators stay on.
    pub(crate) fn is_on(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// Keep coordinators on, or not, from now on.
    #[cfg(test)]
    pub(crate) fn set(&self, on: bool) {
        self.0.store(on, Ordering::Relaxed);
    }
}

/// Whether the setting's `value`, `None` when unset, keeps coordinators on.
fn configured(value: Option<&str>) -> bool {
    value.is_none_or(|value| {
        !matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "0" | "off" | "false" | "no"
        )
    })
}

/// Whether `agent` stays on through a Stop: a channel's coordinator,
/// while [`AlwaysOn`] is on.
pub(crate) fn stays_on(hub: &AgentHub, agent: AgentId) -> bool {
    hub.inbox.always_on.is_on() && channels::is_coordinator_agent(hub, agent)
}

/// Whether anything of `agent` runs: a turn here or on its machine, or a
/// move.
fn runs(state: &LoopState<'_>, agent: AgentId) -> bool {
    state.hub.is_running(agent) || state.cloud.is_running(agent) || state.cloud.is_moving(agent)
}

/// After the user stopped `agent`: a coordinator that stays on and runs
/// nothing any more takes mail again at once. One still winding down a
/// turn takes it once that turn ended ([`release_after_turn`]).
pub(in crate::event_loop) async fn release_if_idle(state: &LoopState<'_>, agent: AgentId) {
    if state.hub.inbox.is_stopped(agent) && stays_on(&state.hub, agent) && !runs(state, agent) {
        release(state, agent).await;
    }
}

/// A turn or move of `agent` ended: a coordinator that stays on takes
/// mail again, so what waited in its queue meanwhile starts next.
pub(in crate::event_loop) fn release_after_turn(hub: &AgentHub, agent: AgentId) {
    if hub.inbox.is_stopped(agent) && stays_on(hub, agent) {
        info!(%agent, "The coordinator's stopped turn ended; it takes mail again");
        hub.inbox.set_stopped(agent, false);
    }
}

async fn release(state: &LoopState<'_>, agent: AgentId) {
    info!(%agent, "Stopped the coordinator's work; it stays on and takes mail again");
    state.hub.inbox.set_stopped(agent, false);
    super::save_now(state).await;
}

/// Mail `work` came for the stopped `agent`, which [`stays_on`]: keep it
/// in its queue, to run once its stopped turn ended. A coordinator that
/// runs nothing any more takes mail again first and gets the mail as
/// usual.
pub(super) async fn hold(state: &mut LoopState<'_>, agent: AgentId, work: Work) {
    if !runs(state, agent) {
        release(state, agent).await;
        super::submit(state, agent, work).await;
        return;
    }
    info!(%agent, "Mail came while the coordinator's stopped turn winds down; it waits");
    state.queued.push_back(agent, work);
    hud::send_queued(state, agent).await;
}

/// The agents of `stopped`, saved as stopped, that stay so: not the
/// coordinators that stay on.
pub(super) fn restorable(hub: &AgentHub, stopped: Vec<AgentId>) -> Vec<AgentId> {
    stopped
        .into_iter()
        .filter(|&agent| !stays_on(hub, agent))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::configured;

    #[test]
    fn the_setting_is_on_unless_turned_off() {
        for (value, on) in [
            (None, true),
            (Some(""), true),
            (Some("1"), true),
            (Some("on"), true),
            (Some("0"), false),
            (Some(" off "), false),
            (Some("FALSE"), false),
            (Some("no"), false),
        ] {
            assert_eq!(configured(value), on, "{value:?}");
        }
    }
}
