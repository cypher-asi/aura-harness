//! "Send to channel": the user moving a message or a to-do sent to the
//! wrong channel ([`UiEvent::SendToChannel`](aura_ui::UiEvent)).
//!
//! # Invariants
//!
//! * A move is not a copy. A queued message leaves its queue, a to-do is
//!   cancelled on its list, and the item is delivered to the chosen
//!   channel's coordinator as if the user had sent it there: a message
//!   through the same routing as a typed one, a to-do onto its list.
//! * The source keeps the item, marked: a message's row is greyed and
//!   reads "moved to #slug" ([`ChannelCommand::Moved`], kept in the chat
//!   notes so a rebuilt chat has it), and a to-do stays on its list,
//!   cancelled, its text ending ` (moved to #slug)`.
//! * Nothing running moves. A queued message that started, a sent message
//!   while its agent's turn runs, and a to-do while its agent works are
//!   refused with a warning in the source chat: stop it first.
//! * A to-do leaves its list before it reaches the other: when the source
//!   can't take the change, nothing moves.
//!
//! # Failure modes
//!
//! An unknown or archived target, or the item's own channel, is refused
//! with a warning; so is a queued entry that is no message.

use super::{blocking, route_user_message, store_of};
use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::delivery::{deliver_with_attachments, prompt_work, submit};
use crate::event_loop::steering::SteerSource;
use crate::event_loop::turns::{Prompt, Work};
use crate::event_loop::ui_events::todos::{apply_note, NoteOutcome};
use crate::event_loop::{agents, hud, inbox, LoopState};
use aura_core_types::attachments::AttachmentRef;
use aura_core_types::AgentId;
use aura_exec_tools::todo::{todo_added_note, todo_moved_note};
use aura_model::Message;
use aura_ui::events::{ChannelCommand, ChannelMove, MoveItem, MovedTo};
use aura_ui::UiCommand;
use tracing::{debug, info};

/// Why the senders of queued work the user moved get no answer here.
pub(crate) const MOVED_BY_USER: &str = "the user moved it to another channel";

/// What the user is told of a queued message that already started.
pub(in crate::event_loop) const ALREADY_STARTED: &str =
    "That message already started; stop it, then move it";

/// What the user is told of a sent message whose turn still runs.
pub(in crate::event_loop) const STOP_MESSAGE_FIRST: &str =
    "Stop the running turn first, then move the message";

/// What the user is told of a to-do whose agent still works.
pub(in crate::event_loop) const STOP_TODO_FIRST: &str =
    "Stop the agent's turn first, then move the to-do";

/// What the user is told when the to-do's agent can't change its list now.
const TODO_NOT_NOW: &str = "This agent's to-dos can't be moved until its chat is open here";

/// The channel a move goes to, and the one it comes from.
struct Ends {
    to: MovedTo,
    coordinator: AgentId,
    /// The slug of the channel the item's agent is in, if any
    from: Option<String>,
}

/// `UiEvent::SendToChannel`: move `moved`'s item to its channel.
pub(in crate::event_loop) async fn handle_move(state: &mut LoopState<'_>, moved: ChannelMove) {
    let agent = state.agent_or_active(&moved.agent_id);
    let ui = AgentUi::new(state.commands.clone(), agent);
    let ends = match ends_of(state, agent, moved.channel_id).await {
        Ok(ends) => ends,
        Err(why) => {
            ui.send(UiCommand::ShowWarning(why)).await;
            return;
        }
    };
    info!(%agent, channel_id = %ends.to.channel_id, "Moving an item to another channel");
    match moved.item {
        MoveItem::Queued { id } => move_queued(state, agent, id, &ends).await,
        MoveItem::Sent { text, at_ms } => move_sent(state, agent, (text, at_ms), &ends).await,
        MoveItem::Todo { todo_id, text } => move_todo(state, agent, (&todo_id, &text), &ends).await,
    }
}

/// Where a move of `agent`'s item to `channel_id` goes, or why it can't.
async fn ends_of(
    state: &LoopState<'_>,
    agent: AgentId,
    channel_id: String,
) -> Result<Ends, String> {
    let store = store_of(&state.hub).map_err(|e| e.to_string())?;
    let read = blocking(store, move |store| {
        let target = store.get(&channel_id)?;
        let source = match store.channel_of(&agent)? {
            Some(id) => store.get(&id)?,
            None => None,
        };
        Ok((target, source))
    })
    .await;
    let (target, source) = read.map_err(|e| format!("Could not read the channels: {e:#}"))?;
    let Some(target) = target.filter(|channel| !channel.archived) else {
        return Err("That channel is gone or archived; nothing was moved".to_string());
    };
    let source = source.filter(|channel| !channel.archived);
    if target.coordinator == agent || source.as_ref().is_some_and(|s| s.id == target.id) {
        return Err(format!(
            "This is #{} already; nothing was moved",
            target.slug
        ));
    }
    Ok(Ends {
        to: MovedTo {
            channel_id: target.id,
            slug: target.slug,
        },
        coordinator: target.coordinator,
        from: source.map(|channel| channel.slug),
    })
}

/// Move queued message `id` of `agent`: it leaves the queue and goes to
/// the channel. One that started meanwhile stays where it is.
async fn move_queued(state: &mut LoopState<'_>, agent: AgentId, id: u64, ends: &Ends) {
    let ui = AgentUi::new(state.commands.clone(), agent);
    if state.queued.text_of(agent, id).is_none() {
        let waits = state.queued.views(agent).iter().any(|item| item.id == id);
        let why = if waits {
            "Only queued messages can be moved to a channel"
        } else {
            ALREADY_STARTED
        };
        hud::send_queued(state, agent).await;
        ui.send(UiCommand::ShowWarning(why.to_string())).await;
        return;
    }
    let Some(Work::Prompt { prompt, .. }) = state.queued.remove(agent, id) else {
        debug!(%agent, id, "Queued message to move is gone");
        return;
    };
    inbox::settle_dropped(&state.hub, agent, (&prompt.text, ""), MOVED_BY_USER);
    hud::send_queued(state, agent).await;
    let text = prompt.text;
    deliver(state, ends.coordinator, text.clone(), prompt.attachments).await;
    mark(&ui, text, None, ends).await;
}

/// Move the sent message `text`, shown sent at `at_ms`, of `agent`, once
/// its turn has stopped. Its agent keeps it in its conversation, told it
/// went elsewhere.
async fn move_sent(
    state: &mut LoopState<'_>,
    agent: AgentId,
    (text, at_ms): (String, u64),
    ends: &Ends,
) {
    let ui = AgentUi::new(state.commands.clone(), agent);
    if is_busy(state, agent) {
        ui.send(UiCommand::ShowWarning(STOP_MESSAGE_FIRST.to_string()))
            .await;
        return;
    }
    deliver(state, ends.coordinator, text.clone(), Vec::new()).await;
    tell_at_rest(state, agent, &moved_note(&text, &ends.to.slug)).await;
    mark(&ui, text, Some(at_ms), ends).await;
}

/// Move to-do `todo_id`, reading `text`, of `agent`'s list, while it is at
/// rest: cancelled and marked there first, then added to the channel's
/// coordinator's list.
async fn move_todo(
    state: &mut LoopState<'_>,
    agent: AgentId,
    (todo_id, text): (&str, &str),
    ends: &Ends,
) {
    let ui = AgentUi::new(state.commands.clone(), agent);
    if is_busy(state, agent) {
        ui.send(UiCommand::ShowWarning(STOP_TODO_FIRST.to_string()))
            .await;
        return;
    }
    open_at_rest(state, agent);
    match apply_note(state, agent, &todo_moved_note(todo_id, &ends.to.slug)).await {
        NoteOutcome::Applied | NoteOutcome::Steered => {}
        NoteOutcome::Unchanged => {
            ui.send(UiCommand::ShowWarning(
                "That to-do is gone or moved already; nothing was moved".to_string(),
            ))
            .await;
            return;
        }
        NoteOutcome::NotNow => {
            ui.send(UiCommand::ShowWarning(TODO_NOT_NOW.to_string()))
                .await;
            return;
        }
    }
    let target = ends.coordinator;
    let note = todo_added_note(text, ends.from.as_deref());
    open_at_rest(state, target);
    if apply_note(state, target, &note).await == NoteOutcome::NotNow {
        // A cloud coordinator at rest: its next turn reads the note.
        submit(
            state,
            target,
            prompt_work(SteerSource::Harness, note, false),
        )
        .await;
    }
}

/// Give `text` and its staged `attachments` to `coordinator` as the user
/// typing it in its chat would: through the channel's mention routing,
/// else to the coordinator. Staged attachments are the app's, so a
/// message with some goes as its prompt.
async fn deliver(
    state: &mut LoopState<'_>,
    coordinator: AgentId,
    text: String,
    attachments: Vec<AttachmentRef>,
) {
    if !attachments.is_empty() {
        let work = Work::Prompt {
            prompt: Prompt::typed(text, attachments),
            shown: false,
        };
        submit(state, coordinator, work).await;
        return;
    }
    if !route_user_message(state, coordinator, &text, &[], false).await {
        deliver_with_attachments(
            state,
            coordinator,
            SteerSource::User,
            text,
            Vec::new(),
            false,
        )
        .await;
    }
}

/// Mark the source chat's message `text` (sent at `at_ms`, or never
/// shown) moved; sent through the agent's chat, so its notes keep it.
async fn mark(ui: &AgentUi, text: String, at_ms: Option<u64>, ends: &Ends) {
    let to = ends.to.clone();
    ui.send(UiCommand::Channel(ChannelCommand::Moved {
        text,
        at_ms,
        to,
    }))
    .await;
}

/// What a source agent is told of its message the user moved.
fn moved_note(text: &str, slug: &str) -> String {
    let quoted: String = text.chars().take(200).collect();
    format!(
        "The user moved their message \"{quoted}\" to channel #{slug}; it is handled there, \
         don't act on it here."
    )
}

/// Keep `note` in `agent`'s conversation when it is at rest here, so its
/// next turn reads it; a session not open here has nothing to tell.
async fn tell_at_rest(state: &mut LoopState<'_>, agent: AgentId, note: &str) {
    if let Some(session) = state.idle.get_mut(&agent) {
        let label = aura_ui::inbox::HARNESS_LABEL;
        session
            .messages
            .push(Message::user(format!("{label}{note}")));
        session.save_checkpoint().await;
    }
}

/// Open `agent`'s session here when it is a local agent at rest whose
/// session isn't open, so its list can change at once.
fn open_at_rest(state: &mut LoopState<'_>, agent: AgentId) {
    if state.idle.contains_key(&agent) || state.cloud.node_writes(agent) || is_busy(state, agent) {
        return;
    }
    match agents::open_session(state, agent) {
        Ok(session) => {
            state.idle.insert(agent, session);
        }
        Err(error) => debug!(%agent, %error, "Could not open a session to move a to-do"),
    }
}

/// Whether `agent` has a turn running, here or in the cloud.
fn is_busy(state: &LoopState<'_>, agent: AgentId) -> bool {
    state.hub.is_running(agent) || state.cloud.is_running(agent)
}
