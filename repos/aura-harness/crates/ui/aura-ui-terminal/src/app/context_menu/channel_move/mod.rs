//! "Send to channel": moving what was sent to the wrong channel to
//! another one, from the right-click menu of a queued message (`dock.rs`),
//! a message the user sent, a TASKS row and a to-do of a plan card in the
//! chat.
//!
//! The item "Send to channel" opens a submenu of every channel but the
//! one the item is in, in the order the CHANNELS list shows them
//! (folds and the search aside), archived ones left out. Picking one
//! sends [`UiEvent::SendToChannel`]; the session moves the item and marks
//! where it stays (`marker.rs`), so the UI changes nothing ahead of it.
//!
//! Nothing running moves: while the agent holding a sent message or a
//! to-do works, the item shows disabled with "stop it first", and the
//! newest sent message, or the to-do, offers Stop, which stops that
//! agent's turn alone (the rest of its channel goes on). An item already
//! moved offers no move.

mod marker;
mod open;

use super::text::ChatCopy;
use super::{ContextMenu, MenuItem, MenuTarget, SubmenuEntry};
use crate::app::App;
use crate::components::{Activity, Message};
use crate::events::{ChannelMove, MessageRole, MoveItem, TodoState, TodoView, UiEvent};

/// What the disabled "Send to channel" says beside it.
pub(crate) const STOP_FIRST: &str = "  stop it first";

/// An item "Send to channel" can move, and whose it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app) struct Movable {
    /// The agent whose queue, chat or list holds it (hex id)
    pub agent_id: String,
    pub item: MoveItem,
    /// Whether its agent works on it now, so it can't move yet
    pub running: bool,
    /// Whether Stop stops what runs it
    pub stoppable: bool,
}

impl App {
    /// What the menu opened on `target` would move, if anything.
    pub(in crate::app) fn movable(&self, target: &MenuTarget) -> Option<Movable> {
        match target {
            MenuTarget::Dock {
                row: super::DockRow::Queued(id),
                ..
            } => (self
                .queue()
                .iter()
                .any(|item| item.id == *id && item.editable))
            .then(|| Movable {
                agent_id: self.active_agent_id.clone(),
                item: MoveItem::Queued { id: *id },
                running: false,
                stoppable: false,
            }),
            MenuTarget::Sent { message, .. } => self.movable_sent(*message),
            MenuTarget::PlanTodo { message, todo } => {
                let id = self.plan_todo_id(*message, *todo)?;
                let todo = (self.hud.todos.iter()).find(|todo| todo.id.as_ref() == Some(&id))?;
                self.movable_todo(self.active_agent_id.clone(), todo)
            }
            MenuTarget::Task(row) => {
                let listed = self.task_list.listed_todo(*row)?;
                self.movable_todo(listed.agent_id, &listed.todo)
            }
            _ => None,
        }
    }

    /// Message `id` of the chat, when the user sent it and it hasn't moved.
    fn movable_sent(&self, id: u64) -> Option<Movable> {
        let message = self.user_message(id)?;
        if message.moved().is_some() {
            return None;
        }
        let running = self.is_busy();
        let newest = (self.messages.iter().rev())
            .find(|message| message.role() == MessageRole::User && message.author().is_none())
            .is_some_and(|newest| newest.version().0 == id);
        Some(Movable {
            agent_id: self.active_agent_id.clone(),
            item: MoveItem::Sent {
                text: message.content().to_string(),
                at_ms: message.timestamp_ms(),
            },
            running,
            stoppable: running && newest,
        })
    }

    /// `todo` of `agent_id`'s list, unless it moved or is closed.
    fn movable_todo(&self, agent_id: String, todo: &TodoView) -> Option<Movable> {
        if todo.moved_to().is_some() || todo.state.is_closed() {
            return None;
        }
        let running = self.agent_working(&agent_id);
        Some(Movable {
            item: MoveItem::Todo {
                todo_id: todo.id.clone()?,
                text: todo.own_content().to_string(),
            },
            running,
            stoppable: running && todo.state == TodoState::InProgress,
            agent_id,
        })
    }

    /// The user's own message `id` of the chat on screen (not a post).
    pub(in crate::app) fn user_message(&self, id: u64) -> Option<&Message> {
        (self.messages.iter()).find(|message| {
            message.version().0 == id
                && message.role() == MessageRole::User
                && message.author().is_none()
                && message.shell_run().is_none()
        })
    }

    /// The id the plan card of message `message` gives its to-do `todo`,
    /// read from its `create_plan` call, as the card lists them.
    pub(in crate::app) fn plan_todo_id(&self, message: u64, todo: usize) -> Option<String> {
        let message = (self.messages.iter()).find(|m| m.version().0 == message)?;
        let Some(Activity::Tool(step)) = message.activity_step() else {
            return None;
        };
        let args = aura_ui::format::parse_tool_args(&step.args);
        let todos = args.get("todos")?.as_array()?;
        let listed = todos.iter().filter(|todo| todo.get("content").is_some());
        let id = listed.clone().nth(todo)?.get("id")?;
        id.as_str().map(str::to_string)
    }

    /// Whether agent `id` has a turn running, as the UI last heard.
    fn agent_working(&self, id: &str) -> bool {
        if id == self.active_agent_id {
            return self.is_busy();
        }
        let members = (self.channels().iter()).flat_map(|channel| channel.members.iter());
        (self.agents.iter().chain(members)).any(|agent| agent.id == id && agent.running)
    }

    /// The channels "Send to channel" offers for an item of `agent_id`:
    /// every one but its own, as CHANNELS orders them, archived ones out.
    pub(in crate::app) fn move_channels(&self, agent_id: &str) -> Vec<SubmenuEntry> {
        (self.channels().iter())
            .filter(|channel| !channel.archived)
            .filter(|channel| {
                channel.coordinator_id != agent_id
                    && !channel.members.iter().any(|member| member.id == agent_id)
            })
            .map(|channel| SubmenuEntry::Channel(channel.id.clone()))
            .collect()
    }

    /// `items` with "Send to channel" (disabled while the item runs) and
    /// Stop added before the last of `before`, when `target` can move;
    /// the disabled ones go in `disabled`.
    pub(in crate::app) fn add_move_items(
        &self,
        target: &MenuTarget,
        items: &mut Vec<MenuItem>,
        disabled: &mut Vec<MenuItem>,
    ) {
        let Some(movable) = self.movable(target) else {
            return;
        };
        if movable.stoppable {
            items.push(MenuItem::Stop);
        }
        if self.move_channels(&movable.agent_id).is_empty() {
            return;
        }
        items.push(MenuItem::SendToChannel);
        if movable.running {
            disabled.push(MenuItem::SendToChannel);
        }
    }

    /// Of `items`, those to grey out on `target`'s menu: "Send to channel"
    /// while the item runs.
    pub(in crate::app) fn running_move_items(
        &self,
        target: &MenuTarget,
        items: &[MenuItem],
    ) -> Vec<MenuItem> {
        let running = self.movable(target).is_some_and(|movable| movable.running);
        (items.iter().copied())
            .filter(|&item| running && item == MenuItem::SendToChannel)
            .collect()
    }

    /// What "Send to channel" says beside it on the menu.
    pub(crate) fn move_detail(&self, menu: &ContextMenu, item: MenuItem) -> &'static str {
        if item == MenuItem::SendToChannel && menu.is_disabled(item) {
            STOP_FIRST
        } else {
            ""
        }
    }

    /// Move what the menu was opened on, `target`, to channel `channel_id`.
    pub(super) fn send_to_channel(&mut self, target: &MenuTarget, channel_id: String) {
        let Some(movable) = self.movable(target).filter(|movable| !movable.running) else {
            return;
        };
        self.try_send_event(UiEvent::SendToChannel(ChannelMove {
            agent_id: movable.agent_id,
            channel_id,
            item: movable.item,
        }));
    }

    /// Stop the turn of the agent that works on what `target` is.
    pub(in crate::app) fn stop_moving_item(&mut self, target: &MenuTarget) {
        if let Some(movable) = self.movable(target).filter(|movable| movable.stoppable) {
            self.try_send_event(UiEvent::Cancel(movable.agent_id));
        }
    }

    /// Run `item` of the menu of a sent message or a plan card's to-do.
    pub(super) fn run_move_target_item(&mut self, item: MenuItem, target: MenuTarget) {
        match (item, target) {
            (MenuItem::Copy, MenuTarget::Sent { copy, .. }) => {
                self.run_text_item(MenuItem::Copy, super::TextTarget::Chat(copy));
            }
            (MenuItem::Stop, target) => self.stop_moving_item(&target),
            _ => {}
        }
    }

    /// The selection of the chat's grid, kept for the menu's Copy.
    fn grid_copy(&self) -> Option<ChatCopy> {
        (self.select.selection.clone())
            .filter(|selection| !selection.is_empty())
            .map(ChatCopy::Grid)
    }
}
