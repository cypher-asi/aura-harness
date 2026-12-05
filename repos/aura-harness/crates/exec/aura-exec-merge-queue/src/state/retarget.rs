//! The queue's target branch changed: what waited on the old one stops
//! waiting.

use super::QueueState;

impl QueueState {
    /// Drop what held the queue on account of its old target: the hold
    /// (a target the remote lacked, a check that failed on it), the broken
    /// target and the entries parked behind it. A hold made by hand
    /// ([`QueueState::paused`]) stays: the user resumes it. Whether
    /// anything changed.
    pub fn drop_target_holds(&mut self) -> bool {
        let mut changed = self.hold.take().is_some();
        changed |= self.broken.take().is_some();
        for entry in &mut self.entries {
            changed |= entry.parked_at.take().is_some();
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::state::Paused;
    use crate::{Hold, HoldKind, MergeRequest, Origin, QueuedPush};
    use chrono::Utc;

    fn hold(reason: &str) -> Hold {
        Hold {
            reason: reason.to_string(),
            kind: HoldKind::Runner,
            since: Utc::now(),
            retry_at: Utc::now(),
            target_tip: None,
            tests: Vec::new(),
            excerpt: None,
            suspects: Vec::new(),
        }
    }

    #[test]
    fn a_new_target_drops_the_old_ones_holds_and_keeps_a_pause() {
        let mut state = QueueState::default();
        state.enqueue(
            MergeRequest {
                push: QueuedPush {
                    branch: "aura/x".to_string(),
                    head: "abc".to_string(),
                    remote: None,
                },
                origin: Origin::default(),
            },
            Utc::now(),
        );
        state.hold = Some(hold("origin has no branch main to merge onto"));
        state.broken = Some(hold("main is broken"));
        state.entries[0].parked_at = Some("old".to_string());
        let paused = Paused {
            reason: "by hand".to_string(),
            by: "user".to_string(),
            since: Utc::now(),
        };
        state.paused = Some(paused.clone());
        assert!(state.drop_target_holds());
        assert!(state.hold.is_none() && state.broken.is_none());
        assert_eq!(state.entries[0].parked_at, None);
        assert_eq!(state.paused, Some(paused));
        assert!(!state.drop_target_holds(), "nothing left to drop");
    }
}
