//! UI events that send an agent work or stop it.

use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::delivery::{deliver_with_attachments, submit};
use crate::event_loop::steering::SteerSource;
use crate::event_loop::turns::Work;
use crate::event_loop::{channels, inbox, LoopState};
use aura_core_types::AgentId;
use aura_ui::events::Attachment;
use aura_ui::{UiCommand, UiEvent};
use tracing::debug;

/// Messages, commands, compaction, builds and cancelling.
pub(super) async fn handle(state: &mut LoopState<'_>, event: UiEvent) {
    match event {
        UiEvent::UserMessage {
            agent_id,
            text,
            shown,
            attachments,
        } => {
            let agent_id = state.agent_or_active(&agent_id);
            user_message(state, agent_id, text, attachments, shown).await;
        }
        UiEvent::RunCommand {
            agent_id,
            command,
            cols,
        } => {
            let agent_id = state.agent_or_active(&agent_id);
            state.hub.inbox.set_stopped(agent_id, false);
            submit(state, agent_id, Work::Command { command, cols }).await;
        }
        UiEvent::Cancel(agent_id) => {
            let agent_id = state.agent_or_active(&agent_id);
            cancel(state, agent_id).await;
        }
        UiEvent::StopCommand(agent_id) => {
            let agent_id = state.agent_or_active(&agent_id);
            stop_command(state, agent_id).await;
        }
        UiEvent::Compact { agent_id, focus } => {
            let agent_id = state.agent_or_active(&agent_id);
            state.hub.inbox.set_stopped(agent_id, false);
            submit(state, agent_id, Work::Compact { focus }).await;
        }
        UiEvent::BuildPlan { agent_id, path } => {
            let agent_id = state.agent_or_active(&agent_id);
            state.hub.inbox.set_stopped(agent_id, false);
            submit(state, agent_id, Work::Build { path }).await;
        }
        UiEvent::Terminal(request) => {
            crate::event_loop::user_terminal::live::handle(state, request).await;
        }
        UiEvent::CondenseNow(asked) => condense_now(state, asked.agent_id, asked.step, asked.text),
        // `domain_of` routes no other event here.
        _ => {}
    }
}

/// Have the title model shorten the line `text` of `agent_id`'s step
/// `step`, through that agent's own kernel. A cloud member's writer is
/// its machine's kernel, which nothing here may write for, so its row
/// keeps the line it cut.
fn condense_now(state: &LoopState<'_>, agent_id: String, step: String, text: String) {
    let Ok(agent) = AgentId::from_hex(&agent_id) else {
        return;
    };
    if !state.cloud.node_writes(agent) {
        state.hub.condense_now(agent, agent_id, step, text);
    }
}

/// Cancel the work of `agent_id`. The user stopping a turn isn't giving
/// up on what it was asked: its inbox answers wait for the next turn. A
/// coordinator that stays on takes mail again once nothing of it runs
/// ([`inbox::always_on`]).
async fn cancel(state: &mut LoopState<'_>, agent_id: AgentId) {
    cancel_work(state, agent_id).await;
    inbox::always_on::release_if_idle(state, agent_id).await;
}

/// [`cancel`]'s stop: everything `agent_id` runs, starts or has queued.
async fn cancel_work(state: &mut LoopState<'_>, agent_id: AgentId) {
    debug!(%agent_id, "Cancel received");
    // A call waiting for an answer holds the turn; deny it so the
    // turn sees the cancellation.
    state.hub.inbox.set_stopped(agent_id, true);
    crate::event_loop::inbox::save_now(state).await;
    state.approvals.cancel_agent(agent_id).await;
    if crate::event_loop::cloud::cancel_start(state, agent_id, "its user cancelled its start").await
    {
        return;
    }
    state.queued.drop_all(agent_id);
    crate::event_loop::hud::send_queued(state, agent_id).await;
    if state.cloud.cancel(agent_id) {
        state.hub.inbox.interrupt(agent_id);
        AgentUi::new(state.commands.clone(), agent_id)
            .send(UiCommand::SetStatus(
                "Stop requested on its machine".to_string(),
            ))
            .await;
        return;
    }
    let cancelled = state.hub.cancel(agent_id);
    if cancelled {
        state.hub.inbox.interrupt(agent_id);
    }
    if state.cloud.is_cloud(agent_id) {
        AgentUi::new(state.commands.clone(), agent_id)
            .send(UiCommand::SetStatus(
                "Stop requested; the remote machine has not confirmed it stopped".to_string(),
            ))
            .await;
        return;
    }
    if let Err(why) = crate::event_loop::os_processes::stop_owned(agent_id).await {
        AgentUi::new(state.commands.clone(), agent_id)
            .send(UiCommand::ShowWarning(format!(
                "Stop requested; cleanup failed: {why}"
            )))
            .await;
        return;
    }
    if !cancelled {
        AgentUi::new(state.commands.clone(), agent_id)
            .send(UiCommand::SetStatus("Cancelled".to_string()))
            .await;
    }
}

/// Stop the commands `agent_id` is running.
async fn stop_command(state: &LoopState<'_>, agent_id: AgentId) {
    let stopped = aura_exec_tools::stop_commands(&agent_id.to_hex());
    debug!(%agent_id, stopped, "Stop command received");
    let status = match stopped {
        0 => "No command running".to_string(),
        1 => "Stopping the command".to_string(),
        n => format!("Stopping {n} commands"),
    };
    AgentUi::new(state.commands.clone(), agent_id)
        .send(UiCommand::SetStatus(status))
        .await;
}

/// A message the user typed to `agent_id`: to the members it mentions
/// when it is a channel's coordinator, else to the agent.
async fn user_message(
    state: &mut LoopState<'_>,
    agent_id: AgentId,
    text: String,
    attachments: Vec<Attachment>,
    shown: bool,
) {
    if !channels::route_user_message(state, agent_id, &text, &attachments, shown).await {
        let source = SteerSource::User;
        deliver_with_attachments(state, agent_id, source, text, attachments, shown).await;
    }
}
