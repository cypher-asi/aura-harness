//! The processor's early check of the queue's GitHub login: before
//! anything is tested, a push that would be refused holds the queue with
//! [`crate::LOGIN_EXPIRED`] on the Queue tab, instead of failing at the
//! end of a ten-minute test run.
//!
//! ## Invariants
//!
//! - The check runs when the processor starts, and before each step while
//!   an entry waits; an idle queue doesn't call GitHub every poll.
//! - Only the login hold is ever ended here: a hold of any other kind or
//!   reason is left as it is.

use super::{Processor, QueueEvent};
use crate::integrate::LOGIN_EXPIRED;
use crate::report::Hold;
use crate::state::QueueState;
use chrono::Utc;

impl Processor {
    /// Check the queue's push access, hold on a refused login and end the
    /// login hold once access is back. `true` when a step may run; `false`
    /// while the login is refused.
    pub async fn check_access(&self) -> bool {
        let found = self.queue.inner.integrator.push_access().await;
        let refused = found.is_some();
        let changed = self
            .queue
            .change(move |state| match found {
                Some(hold) => hold_for_login(state, hold),
                None => end_login_hold(state),
            })
            .await;
        match changed {
            Ok(true) if refused => {
                tracing::warn!("The merge queue's GitHub login is refused; holding until it works");
                self.queue.announce(QueueEvent::Changed);
            }
            Ok(true) => {
                tracing::info!("The merge queue's GitHub login works again; going on");
                self.queue.announce(QueueEvent::Changed);
            }
            Ok(false) => {}
            Err(error) => tracing::warn!(%error, "Could not save the merge queue's login hold"),
        }
        !refused
    }

    /// [`Self::check_access`] before a step, when an entry waits; `true`
    /// without asking when none does.
    pub(super) async fn access_for_step(&self) -> bool {
        if !self.queue.inner.seen.lock().await.has_queued() {
            return true;
        }
        self.check_access().await
    }
}

/// Hold `state` for its login, keeping when an existing login hold
/// began. Returns whether it was not held for it already.
fn hold_for_login(state: &mut QueueState, hold: Hold) -> bool {
    let since = match &state.hold {
        Some(held) if held.reason == LOGIN_EXPIRED => {
            let since = held.since;
            state.hold = Some(Hold { since, ..hold });
            return false;
        }
        _ => Utc::now(),
    };
    state.hold = Some(Hold { since, ..hold });
    true
}

/// End `state`'s login hold; whether it had one.
fn end_login_hold(state: &mut QueueState) -> bool {
    let held = state
        .hold
        .as_ref()
        .is_some_and(|hold| hold.reason == LOGIN_EXPIRED);
    if held {
        state.hold = None;
    }
    held
}

#[cfg(test)]
mod tests;
