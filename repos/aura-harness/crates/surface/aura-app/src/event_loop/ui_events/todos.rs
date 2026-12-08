//! UI events that change an agent's todo list by hand
//! ([`UiEvent::EditTodo`]): an item deleted or reworded from the to-do
//! drawer's right-click menu.
//!
//! The change goes to the agent as a note whose last line applies it
//! ([`user_edit_note`]), read the way the agents' reports are
//! ([`apply_reports`]):
//!
//! - An agent at rest here has the change made to its list at once. The
//!   note joins its conversation as a harness message, so its next turn
//!   reads it and a list rebuilt from the conversation keeps it; the
//!   session is checkpointed, its plan file updated while it builds one,
//!   and the UI sent the new list.
//! - An agent whose turn runs, here or in the cloud, gets the note sent
//!   into the turn, whose loop applies it before its next model call and
//!   reports the new list.
//! - Any other (a cloud agent at rest, a session not opened here) can't
//!   take it now: the user is told, and the UI gets the list back as it
//!   was.
//!
//! The note is not written to the agent's record. A session restored from
//! the record alone, without its checkpoint, loses a change made at rest.

use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::agents::AgentSession;
use crate::event_loop::delivery::steer;
use crate::event_loop::hud::{send_session_of, todo_views};
use crate::event_loop::steering::SteerSource;
use crate::event_loop::LoopState;
use aura_core_types::AgentId;
use aura_exec_tools::plan_tools::sync_todo_list;
use aura_exec_tools::todo::{apply_reports, user_edit_note, UserEdit};
use aura_model::Message;
use aura_ui::events::{TodoChange, TodoEdit};
use aura_ui::{UiCommand, UiEvent};
use tracing::{debug, warn};

/// What the user is told when the agent can't take the change now.
pub(in crate::event_loop) const NOT_NOW: &str =
    "This agent's to-dos can be changed while it works or once its chat is open here";

/// Todo edits.
pub(super) async fn handle(state: &mut LoopState<'_>, event: UiEvent) {
    // `domain_of` routes no other event here.
    let UiEvent::EditTodo(edit) = event else {
        return;
    };
    let agent_id = state.agent_or_active(&edit.agent_id);
    let note = note_of(&edit);
    let deleting = matches!(edit.change, TodoChange::Delete);
    let outcome = apply_session_note(state, agent_id, &note, deleting).await;
    if deleting {
        let command = if outcome == NoteOutcome::Steered {
            UiCommand::TodoDeleteSteered(edit.todo_id.clone())
        } else {
            UiCommand::TodoDeleteFinished(edit.todo_id.clone())
        };
        AgentUi::new(state.commands.clone(), agent_id)
            .send(command)
            .await;
    }
    match outcome {
        NoteOutcome::Applied | NoteOutcome::Unchanged => {}
        NoteOutcome::Steered => {
            debug!(%agent_id, todo = %edit.todo_id, "Todo edit sent into the running turn");
        }
        NoteOutcome::NotNow => {
            AgentUi::new(state.commands.clone(), agent_id)
                .send(UiCommand::ShowWarning(NOT_NOW.to_string()))
                .await;
            send_session_of(state, agent_id).await;
        }
    }
}

/// What became of a note that changes an agent's todo list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::event_loop) enum NoteOutcome {
    /// The agent is at rest here and its list changed
    Applied,
    /// The agent is at rest here and the note changed nothing (an item
    /// gone already, the same text)
    Unchanged,
    /// It went into the agent's running turn, which applies it
    Steered,
    /// The agent can't take it now (a cloud agent at rest, a session not
    /// opened here)
    NotNow,
}

/// Give `agent_id` the `note` that changes its todo list: applied at
/// once at rest, sent into its running turn, or not taken now.
pub(in crate::event_loop) async fn apply_note(
    state: &mut LoopState<'_>,
    agent_id: AgentId,
    note: &str,
) -> NoteOutcome {
    apply_session_note(state, agent_id, note, false).await
}

async fn apply_session_note(
    state: &mut LoopState<'_>,
    agent_id: AgentId,
    note: &str,
    require_checkpoint: bool,
) -> NoteOutcome {
    let ui = AgentUi::new(state.commands.clone(), agent_id);
    if let Some(session) = state.idle.get_mut(&agent_id) {
        return if apply_at_rest(session, &ui, note, require_checkpoint).await {
            NoteOutcome::Applied
        } else {
            NoteOutcome::Unchanged
        };
    }
    if steer(state, agent_id, SteerSource::Harness, note).await {
        return NoteOutcome::Steered;
    }
    NoteOutcome::NotNow
}

/// The note that tells the agent of `edit` and applies it.
fn note_of(edit: &TodoEdit) -> String {
    let change = match &edit.change {
        TodoChange::Delete => UserEdit::Delete,
        TodoChange::Content(text) => UserEdit::Reword(text),
    };
    user_edit_note(&edit.todo_id, change)
}

/// Make the change `note` says to `session`'s list, at rest, and keep the
/// note in its conversation. A note that changes nothing (an item gone
/// already, the same text) only sends the list again, so the UI drops
/// what it changed ahead of the answer. Returns whether the list changed.
async fn apply_at_rest(
    session: &mut AgentSession,
    ui: &AgentUi,
    note: &str,
    require_checkpoint: bool,
) -> bool {
    let Some(next) = apply_reports(&session.todos, note) else {
        ui.send(UiCommand::SetTodos(todo_views(&session.todos)))
            .await;
        return false;
    };
    let previous = std::mem::replace(&mut session.todos, next);
    session.messages.push(Message::user(format!(
        "{}{note}",
        aura_ui::inbox::HARNESS_LABEL
    )));
    if require_checkpoint {
        if let Err(error) = session.try_save_checkpoint().await {
            session.todos = previous;
            session.messages.pop();
            ui.send(UiCommand::SetTodos(todo_views(&session.todos)))
                .await;
            ui.send(UiCommand::ShowWarning(format!(
                "Could not save the to-do deletion; the item was restored: {error}"
            )))
            .await;
            return false;
        }
    }
    mirror_list(session).await;
    ui.send(UiCommand::SetTodos(todo_views(&session.todos)))
        .await;
    if !require_checkpoint {
        session.save_checkpoint().await;
    }
    true
}

/// Show `session`'s new list where its turns show theirs: the plan file
/// it builds, its task, and the claims on the paths its items change.
async fn mirror_list(session: &AgentSession) {
    let agent_id: AgentId = session.agent_id();
    if let Some(hub) = session.hub.hub() {
        hub.note_todos(agent_id, &session.todos);
    }
    let views = todo_views(&session.todos);
    let items = session
        .todos
        .iter()
        .map(|todo| todo.id.clone())
        .zip(views)
        .collect();
    session.tasks.set_items(agent_id, items).await;
    let Some(path) = session
        .active_plan
        .as_deref()
        .filter(|_| session.building_plan)
    else {
        return;
    };
    let plan = session.kernel.agent_workspace().join(path);
    if let Err(e) = sync_todo_list(&plan, &session.todos) {
        warn!(%agent_id, %path, error = %e, "Could not mirror a todo edit into the plan");
    }
}
