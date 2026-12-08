//! What a run under way waits on when it waits on something outside it:
//! a GitHub check, a read of the remote, the landing push
//! (`docs/merge-queue-runner.md`, "Heartbeat and run state").
//!
//! A step that runs no check (the land step) printed nothing while it
//! waited, and read as quiet, then stuck, with no word of why (r302 sat
//! 30 minutes in its land step). Now the integrator names each wait
//! ([`Feed::wait_on`]): it becomes the run's status at once and rides on
//! every heartbeat ([`super::Pulse::waiting`]) with when it began, so a
//! listener can say `waiting 12 min on GitHub check cargo test on PR
//! #889` however long it lasts.
//!
//! ## Invariants
//!
//! - A wait lasts until the next wait, the next step or the run's end:
//!   [`Feed::stage`], [`Feed::begin`] and [`Feed::end`] forget it.
//! - Naming the same wait again keeps when it began, and sends nothing:
//!   a poll loop may name its wait on every round.

use super::Feed;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// What a run under way waits on, and since when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingOn {
    /// What it waits on, in a few words (`GitHub check cargo test on
    /// PR #889`)
    pub what: String,
    /// When it began waiting on it
    pub since: DateTime<Utc>,
}

impl Feed {
    /// The run under way here waits on `what` from now, unless it already
    /// did: its status says so, and its heartbeat carries it.
    pub fn wait_on(&self, what: impl Into<String>) {
        let what = what.into();
        {
            let mut state = self.state();
            if state.waiting.as_ref().is_some_and(|w| w.what == what) {
                return;
            }
            state.waiting = Some(WaitingOn {
                what: what.clone(),
                since: Utc::now(),
            });
        }
        self.status(format!("waiting on {what}"));
    }

    /// What the run under way here waits on now, if anything.
    #[must_use]
    pub fn waiting(&self) -> Option<WaitingOn> {
        self.state().waiting.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::{LiveKind, Stage};

    #[tokio::test]
    async fn a_wait_is_said_once_and_kept_until_the_next_step() {
        let feed = Feed::new();
        feed.begin(&[crate::live::tests::entry("q1", "aura/a")]);
        let (_, mut events) = feed.subscribe();
        feed.wait_on("GitHub check cargo test on PR #889");
        let first = feed.waiting().map(|w| w.since);
        feed.wait_on("GitHub check cargo test on PR #889");
        assert_eq!(
            feed.waiting().map(|w| w.since),
            first,
            "same wait, same start"
        );
        let said = events.try_recv().map(|event| event.kind).ok();
        assert_eq!(
            said,
            Some(LiveKind::Status {
                text: "waiting on GitHub check cargo test on PR #889".to_string()
            })
        );
        assert!(events.try_recv().is_err(), "said once");
        feed.stage(Stage::Land, "landing");
        assert_eq!(feed.waiting(), None, "a step forgets it");
        feed.wait_on("the push to main");
        feed.end(true);
        assert_eq!(feed.waiting(), None, "the end forgets it");
    }
}
