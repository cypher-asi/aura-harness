//! A cloud agent while the hub is down.
//!
//! # Invariant
//!
//! An agent the saved placements put on a cloud machine never runs on
//! this computer because the hub isn't connected: without the hub it only
//! looks local ([`CloudState::is_cloud`] needs a hub). Its work first
//! connects the hub. If that fails, a cloud hub holds the assignment for
//! an explicit retry. A desktop reports the refusal to the sender.

use super::submit::refused;
use super::*;

impl CloudState {
    /// A disconnected cloud member would otherwise look local, bypassing
    /// both ownership and remote workspace verification during recovery.
    pub(in crate::event_loop) fn placement_pending(&self, agent: AgentId) -> bool {
        self.awaiting_connection(agent)
            || (self.hub().is_none() && self.shared.saved.lock().contains_key(&agent))
    }

    /// Whether `agent` runs on this computer: it is not being moved, no
    /// cloud machine runs it, and while the hub is down the saved
    /// placements don't put it on one either.
    pub(in crate::event_loop) async fn runs_here(&self, agent: AgentId) -> bool {
        if self.is_moving(agent) || self.is_running(agent) || self.machine_of(agent).is_some() {
            return false;
        }
        !self.needs_connection(agent).await
    }

    /// Check the saved machine before treating a submission or manual
    /// retry as a request to place an unassigned member.
    pub(super) async fn needs_connection(&self, agent: AgentId) -> bool {
        self.hub().is_none() && self.saved_on_cloud(agent).await
    }

    /// Whether the placements saved here put `agent` on a cloud machine.
    /// Only asked while the hub is down; read off the runtime.
    async fn saved_on_cloud(&self, agent: AgentId) -> bool {
        let Some(home) = self.saved.clone() else {
            return false;
        };
        let saved =
            tokio::task::spawn_blocking(move || aura_engine_cloud::hub::saved_cloud_agents(&home))
                .await;
        saved.is_ok_and(|agents| agents.contains(&agent))
    }
}

/// Read the cloud agents the hub saved into what the UI marks, so they
/// show their cloud from the start, hub or no hub. Off the runtime.
pub(super) async fn load_saved(state: &LoopState<'_>) {
    let Some(home) = state.cloud.saved.clone() else {
        return;
    };
    let read = move || aura_engine_cloud::hub::saved_placements(&home);
    if let Ok(saved) = tokio::task::spawn_blocking(read).await {
        info!(agents = saved.len(), "Read the cloud agents the hub saved");
        *state.cloud.shared.saved.lock() = saved;
    }
}

/// Try to reconnect the saved placement. A cloud hub keeps the work even
/// if it cannot begin the connection, until the user retries.
pub(super) async fn reconnect(state: &mut LoopState<'_>, agent: AgentId) -> bool {
    info!(%agent, "A cloud agent's work came while the cloud is down; connecting first");
    let Err(why) = super::connection::begin_connection(state).await else {
        return true;
    };
    if state.hub.claim_for_cloud(agent) {
        lock(&state.hub.cloud_starts).remove(&agent);
        super::member_start::hold_access(state, agent, why, None).await;
        return false;
    }
    let note = offline_note(&why);
    state.hub.status.fail(agent, &note);
    refused(state, agent, note).await;
    false
}

/// What a cloud agent's chat, and whoever is owed its answer, are told
/// when its work came while the cloud couldn't be connected, `why`.
fn offline_note(why: &str) -> String {
    let why = why.trim().trim_end_matches('.');
    format!(
        "Not run: this agent runs on a cloud machine, and the cloud can't be reached \
         ({why}). It did not run on this computer instead; send it again once the cloud is up."
    )
}

#[cfg(test)]
impl CloudState {
    /// Read saved placements from `home`, as the app reads its own.
    pub(in crate::event_loop) fn read_saved_from(&mut self, home: &Path) {
        self.saved = Some(home.to_path_buf());
    }

    /// Note a cloud turn of `agent` under way, as submitting one does.
    pub(in crate::event_loop) fn start_turn(&self, agent: AgentId) {
        self.shared
            .running
            .lock()
            .insert(agent, CancellationToken::new());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_says_it_did_not_run_here() {
        assert_eq!(
            offline_note(" no boxd key. "),
            "Not run: this agent runs on a cloud machine, and the cloud can't be reached \
             (no boxd key). It did not run on this computer instead; send it again once the \
             cloud is up."
        );
    }
}
