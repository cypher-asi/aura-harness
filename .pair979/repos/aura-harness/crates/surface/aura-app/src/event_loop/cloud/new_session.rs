//! `/new` for cloud agents: a new session on the agent's node.

use super::*;

/// `/new` for a cloud agent: its node writes the `SessionStart`, waking
/// the machine if it sleeps, and the hub copies it here. Returns whether
/// the node was asked; a failure is said in the agent's chat.
pub(in crate::event_loop) async fn new_session(state: &mut LoopState<'_>, agent: AgentId) -> bool {
    if let Some(root) = state.cloud.machine_root(agent) {
        let note = spawned_on_machine(state, agent, root);
        system(state, agent, note).await;
        return false;
    }
    if state.cloud.is_moving(agent) {
        system(
            state,
            agent,
            "This agent is moving between machines; start a new session when the move is done.",
        )
        .await;
        return false;
    }
    let Some(hub) = state.cloud.hub() else {
        return false;
    };
    if let Some(refusal) = foreign_owner(state, &hub, agent) {
        system(state, agent, refusal).await;
        return false;
    }
    if state.cloud.is_running(agent) {
        system(
            state,
            agent,
            "The cloud agent is still working; wait or stop it first.",
        )
        .await;
        return false;
    }
    start_new_session(state, hub, agent);
    true
}

/// Ask `agent`'s node for a new session. Prompts wait while it starts
/// one, so none runs in the old one.
fn start_new_session(state: &LoopState<'_>, hub: Arc<CloudHub>, agent: AgentId) {
    state
        .cloud
        .shared
        .running
        .lock()
        .insert(agent, CancellationToken::new());
    let shared = Arc::clone(&state.cloud.shared);
    let ui = AgentUi::new(state.commands.clone(), agent);
    tokio::spawn(async move {
        let result = hub.new_session(agent).await;
        shared.end_turn(agent, None);
        if let Err(err) = result {
            warn!(%agent, error = %err, "the cloud node did not start a new session");
            ui.send(UiCommand::ShowMessage(MessageData::new(
                MessageRole::System,
                format!("Could not start a new session on the cloud machine; the agent keeps its conversation: {err}"),
            )))
            .await;
        }
    });
}
