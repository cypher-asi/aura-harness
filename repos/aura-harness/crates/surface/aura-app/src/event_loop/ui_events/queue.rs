//! UI events that edit the queue of work waiting for an agent.

use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::delivery::send_queued_now;
use crate::event_loop::inbox::{self, REMOVED_BY_USER};
use crate::event_loop::turns::Work;
use crate::event_loop::uploads::staging::{Job, Then};
use crate::event_loop::{hud, queue, uploads, LoopState};
use aura_core_types::attachments::AttachmentRef;
use aura_core_types::AgentId;
use aura_ui::events::Attachment;
use aura_ui::{UiCommand, UiEvent};
use tracing::debug;

/// Why the sender of queued work the user edited its request out of gets
/// no answer.
const EDITED_BY_USER: &str = "the user edited it out of the agent's queued work";

/// What the user is told when the entry they removed already started.
pub(in crate::event_loop) const ALREADY_STARTED: &str =
    "That message already started; it can't be removed now";

/// Queue edits.
pub(super) async fn handle(state: &mut LoopState<'_>, event: UiEvent) {
    match event {
        UiEvent::SendQueuedNow(agent_id) => {
            let agent_id = state.agent_or_active(&agent_id);
            send_queued_now(state, agent_id).await;
        }
        UiEvent::RemoveQueued { agent_id, id } => {
            let agent_id = state.agent_or_active(&agent_id);
            remove(state, agent_id, id).await;
        }
        UiEvent::EditQueued {
            agent_id,
            id,
            text,
            attachments,
        } => {
            let agent_id = state.agent_or_active(&agent_id);
            edit(state, agent_id, id, (text, attachments)).await;
        }
        UiEvent::MoveQueued { agent_id, id, to } => {
            let agent_id = state.agent_or_active(&agent_id);
            if !state.queued.move_to(agent_id, id, to) {
                debug!(%agent_id, id, "Queued entry to move is gone");
            }
            hud::send_queued(state, agent_id).await;
        }
        UiEvent::SendQueuedItemNow { agent_id, id } => {
            let agent_id = state.agent_or_active(&agent_id);
            send_item_now(state, agent_id, id).await;
        }
        // `domain_of` routes no other event here.
        _ => {}
    }
}

/// Take queued entry `id` of `agent_id` out. What it carried from the
/// inbox won't run: its senders hear so, and the stall sweep won't ask
/// for it back. One that started meanwhile can't be: the user is told.
async fn remove(state: &mut LoopState<'_>, agent_id: AgentId, id: u64) {
    let gone = match state.queued.remove(agent_id, id) {
        Some(Work::Prompt { prompt, .. }) => {
            inbox::settle_dropped(&state.hub, agent_id, (&prompt.text, ""), REMOVED_BY_USER);
            false
        }
        Some(_) => false,
        None => {
            debug!(%agent_id, id, "Queued entry to remove is gone");
            true
        }
    };
    hud::send_queued(state, agent_id).await;
    if gone {
        AgentUi::new(state.commands.clone(), agent_id)
            .send(UiCommand::ShowWarning(ALREADY_STARTED.to_string()))
            .await;
    }
}

/// Give queued message `id` of `agent_id` the text `text` and the
/// `attachments` added in the edit, staged first as a sent message's are
/// (off the loop when one is a file carried by its path).
async fn edit(
    state: &mut LoopState<'_>,
    agent_id: AgentId,
    id: u64,
    (text, attachments): (String, Vec<Attachment>),
) {
    let job = Job {
        agent: agent_id,
        attachments,
        then: Then::EditQueued { id, text },
    };
    uploads::staging::run(state, job).await;
}

/// Give queued message `id` of `agent_id` the text `text` and the
/// attachments of the edit, staged as `added`. An edit that drops a
/// request's marker drops the request, as a removal does.
pub(in crate::event_loop) async fn edit_queued_staged(
    state: &mut LoopState<'_>,
    agent_id: AgentId,
    id: u64,
    text: String,
    added: Result<Vec<AttachmentRef>, String>,
) {
    let before = state.queued.text_of(agent_id, id).unwrap_or_default();
    let after = text.clone();
    let added = match added {
        Ok(added) => added,
        Err(problem) => {
            hud::send_queued(state, agent_id).await;
            AgentUi::new(state.commands.clone(), agent_id)
                .send(UiCommand::ShowWarning(format!(
                    "Queue edit not saved: {problem}. Edit the original message and reattach the files to retry."
                )))
                .await;
            return;
        }
    };
    let outcome = state.queued.edit(agent_id, id, (text, added));
    if outcome == queue::EditOutcome::Applied {
        inbox::settle_dropped(&state.hub, agent_id, (&before, &after), EDITED_BY_USER);
    } else {
        debug!(%agent_id, id, ?outcome, "Queued entry was not edited");
    }
    hud::send_queued(state, agent_id).await;
    if let Some(warning) = outcome.warning() {
        AgentUi::new(state.commands.clone(), agent_id)
            .send(UiCommand::ShowWarning(warning.to_string()))
            .await;
    }
}

/// Move queued entry `id` of `agent_id` to the front and send it now.
async fn send_item_now(state: &mut LoopState<'_>, agent_id: AgentId, id: u64) {
    if state.queued.move_to(agent_id, id, 0) {
        hud::send_queued(state, agent_id).await;
        send_queued_now(state, agent_id).await;
    } else {
        debug!(%agent_id, id, "Queued entry to send now is gone");
        hud::send_queued(state, agent_id).await;
        AgentUi::new(state.commands.clone(), agent_id)
            .send(UiCommand::ShowWarning(
                "That message already started or was removed; nothing was sent now".to_string(),
            ))
            .await;
    }
}
