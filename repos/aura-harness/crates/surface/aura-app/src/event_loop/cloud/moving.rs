//! The mark an agent carries while it moves between machines.

use super::*;

/// Holds `agent` as moving for as long as it lives: work sent to it
/// waits in its queue, the local kernel leaves its record alone and its
/// footer switch shows the move. On drop, the loop lets the agent go and
/// starts its queue. With no listener, the mark frees the agent itself.
/// Taking and dropping the mark wake the HOST publisher, so the
/// switch changes as the move starts and as it ends, however it ends.
pub(super) struct MoveMark {
    shared: Arc<Shared>,
    agent: AgentId,
    pub(super) returned: Option<aura_core_auth::Owner>,
}

impl MoveMark {
    pub(super) fn take(shared: &Arc<Shared>, agent: AgentId) -> Self {
        shared.moving.lock().insert(agent);
        shared.publish_now();
        Self {
            shared: Arc::clone(shared),
            agent,
            returned: None,
        }
    }

    /// Release queued work as soon as the machine is ready. Until the hub
    /// answers, keep just the placement switch busy.
    pub(super) fn checking_hub(self) -> HubCheck {
        self.shared.checking_hub.lock().insert(self.agent);
        let identity = placement_identity(&self.shared, self.agent);
        HubCheck {
            shared: Arc::clone(&self.shared),
            agent: self.agent,
            identity,
        }
    }
}

fn placement_identity(shared: &Shared, agent: AgentId) -> Option<(String, Option<String>)> {
    let hub = shared.hub.lock().clone()?;
    hub.ready_placement_identity(agent)
}

pub(super) struct HubCheck {
    shared: Arc<Shared>,
    agent: AgentId,
    identity: Option<(String, Option<String>)>,
}

impl HubCheck {
    // The coordinator is free to take work while its hub activates.
    // A recall or archive in that window invalidates the success message.
    pub(super) fn still_placed(&self, agents: &AgentHub) -> bool {
        let active = lock(&agents.registry)
            .find(self.agent)
            .is_some_and(|row| !row.archived && !row.removed);
        active
            && placement::live_channel(agents, self.agent)
            && self.identity.is_some()
            && placement_identity(&self.shared, self.agent) == self.identity
    }
}

impl Drop for HubCheck {
    fn drop(&mut self) {
        self.shared.checking_hub.lock().remove(&self.agent);
        self.shared.publish_now();
    }
}

impl Drop for MoveMark {
    fn drop(&mut self) {
        let ended = match self.returned.take() {
            Some(owner) => Ended::Returned(self.agent, owner),
            None => Ended::Move(self.agent),
        };
        if !self.shared.tell_loop(ended) {
            self.shared.moving.lock().remove(&self.agent);
        }
        self.shared.publish_now();
    }
}

/// Hold `agent`'s work, as a move does, while `restore` brings its
/// checkpoint into its worktree here; the loop then starts what it
/// queued meanwhile (R3.1).
pub(in crate::event_loop) fn hold_for_restore(
    state: &LoopState<'_>,
    agent: AgentId,
    restore: impl std::future::Future<Output = ()> + Send + 'static,
) {
    let shared = Arc::clone(&state.cloud.shared);
    shared.moving.lock().insert(agent);
    tokio::spawn(async move {
        restore.await;
        if !shared.tell_loop(Ended::Restored(agent)) {
            shared.moving.lock().remove(&agent);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wake waits for a publisher that isn't listening yet, so this
    /// returns at once when one was sent.
    async fn woken(shared: &Shared) -> bool {
        tokio::time::timeout(Duration::from_secs(1), shared.changed.notified())
            .await
            .is_ok()
    }

    #[tokio::test]
    async fn hub_activation_holds_only_the_switch_and_cleans_up_on_cancellation() {
        let shared = Arc::new(Shared::default());
        let agent = AgentId::new([3; 32]);
        let check = MoveMark::take(&shared, agent).checking_hub();
        assert!(!shared.moving.lock().contains(&agent));
        let state = placement_state(None, &shared, agent, &aura_core_auth::Owner::Local);
        assert_eq!(state.moving.as_deref(), Some("checking cloud hub"));
        drop(check);
        assert!(shared.checking_hub.lock().is_empty());
    }

    #[tokio::test]
    async fn a_mark_holds_the_move_and_wakes_the_publisher_as_it_starts_and_ends() {
        let shared = Arc::new(Shared::default());
        let agent = AgentId::new([3; 32]);
        let mark = MoveMark::take(&shared, agent);
        assert!(shared.moving.lock().contains(&agent));
        assert!(woken(&shared).await, "the switch shows the move");
        drop(mark);
        assert!(!shared.moving.lock().contains(&agent));
        assert!(woken(&shared).await, "and where the agent is after it");
    }
}
