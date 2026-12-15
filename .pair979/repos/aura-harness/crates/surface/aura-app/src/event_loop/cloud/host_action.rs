use super::placement::turned_down;
use super::*;

/// Work `action` if it isn't about the agent's machine: `true` when it
/// was.
async fn handled_without_a_machine(
    state: &mut LoopState<'_>,
    agent: AgentId,
    action: HostAction,
) -> bool {
    match action {
        HostAction::MoveAnyway | HostAction::LocalAll => {
            super::local_fallback::handle(state, agent, action == HostAction::LocalAll).await;
        }
        HostAction::StopRunner => stop_runner(state, agent),
        HostAction::RevokeHub => super::revoke_hub::handle(state, agent).await,
        HostAction::RenewHubAccess => super::renew_hub::handle(state, agent).await,
        _ => return false,
    }
    true
}

/// A HOST button or `/cloud pull|sleep|wake`.
pub(in crate::event_loop) async fn handle_host_action(
    state: &mut LoopState<'_>,
    agent_hex: &str,
    action: HostAction,
) {
    let agent = state.agent_or_active(agent_hex);
    if handled_without_a_machine(state, agent, action).await {
        return;
    }
    let (Some(hub), Some(placed)) = (state.cloud.hub(), state.cloud.machine_of(agent)) else {
        system(
            state,
            agent,
            "This agent runs on this machine; `/cloud` moves it to a cloud machine.",
        )
        .await;
        return;
    };
    if let Some(refusal) = foreign_owner(state, &hub, placed) {
        system(state, agent, refusal).await;
        return;
    }
    if action == HostAction::Replace {
        // The agent's own machine: one it was spawned on isn't its to
        // replace, which the replace's checks say.
        super::user_replace::handle(state, &hub, agent).await;
        return;
    }
    if action == HostAction::Destroy {
        if turned_down(state, placed).await {
            return;
        }
        move_anyway::handle(state, hub, placed, action).await;
        return;
    }
    let ui = AgentUi::new(state.commands.clone(), agent);
    let agents = Arc::clone(&state.hub);
    let span = tracing::info_span!("host", %agent, ?action);
    tokio::spawn(async move {
        let noting = host_action_note(&hub, &agents, placed, action, &ui);
        let Some(note) = tracing::Instrument::instrument(noting, span).await else {
            return;
        };
        ui.send(UiCommand::ShowMessage(MessageData::new(
            MessageRole::System,
            note,
        )))
        .await;
    });
}

/// Stop the merge queue's cloud runners, saying how in `agent`'s chat.
fn stop_runner(state: &LoopState<'_>, agent: AgentId) {
    let ui = AgentUi::new(state.commands.clone(), agent);
    tokio::spawn(async move {
        let note = crate::event_loop::factory::runner::stop_all().await;
        ui.send(UiCommand::ShowMessage(MessageData::new(
            MessageRole::System,
            note,
        )))
        .await;
    });
}

/// Run `action` on `agent`'s machine, `agents` naming who in a wake's
/// records. Returns the note to show, or `None` when there is none (a
/// wake's console already says how it went).
async fn host_action_note(
    hub: &Arc<CloudHub>,
    agents: &Arc<AgentHub>,
    agent: AgentId,
    action: HostAction,
    ui: &AgentUi,
) -> Option<String> {
    let note = match action {
        HostAction::Pull => match hub.pull(agent).await {
            Ok(outcome) => format!("Cloud changes: {}.", outcome.describe()),
            Err(err) => format!("Could not pull the cloud changes: {err}"),
        },
        HostAction::Sleep => match hub.sleep(agent).await {
            Ok(()) => "The cloud machine is asleep; it wakes on the next message.".to_string(),
            Err(err) => format!("Could not put the machine to sleep: {err}"),
        },
        HostAction::Wake => {
            let console = BootConsoleUi::new(ui.clone(), BootKind::Wake)
                .about(agents)
                .cause("user");
            let (boot, events) = BootReporter::channel();
            let shown = console.pump(events);
            let result = console.within(hub.wake(agent, &boot)).await;
            drop(boot);
            let _ = shown.await;
            let (ok, note) = match result {
                Ok(()) => (true, "The cloud machine is awake.".to_string()),
                Err(err) => (false, format!("Could not wake the machine: {err}")),
            };
            if console.end(ok, note.clone()).await {
                return None;
            }
            note
        }
        HostAction::Flip
        | HostAction::LocalAll
        | HostAction::StopRunner
        | HostAction::MoveAnyway
        | HostAction::Destroy
        | HostAction::Replace
        | HostAction::RevokeHub
        | HostAction::RenewHubAccess => return None,
    };
    Some(note)
}
