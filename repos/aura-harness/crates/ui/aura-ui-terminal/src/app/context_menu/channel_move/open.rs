//! Opening the menus "Send to channel" is on: a message the user sent and
//! a to-do of a plan card, by a right click in the chat (the grid's, or
//! a front end's own), and a queued message from the keyboard.

use super::super::{ContextMenu, MenuItem, MenuTarget};
use crate::app::{contains, App, AppState};
use crate::components::{Activity, PlanCard};
use ratatui::layout::Position;

impl App {
    /// Open the menu of `target` at `anchor` with `items` first, those of
    /// `disabled` greyed, then what "Send to channel" adds. Returns
    /// whether one opened.
    fn open_move_menu(
        &mut self,
        target: MenuTarget,
        (mut items, mut disabled): (Vec<MenuItem>, Vec<MenuItem>),
        anchor: Position,
    ) -> bool {
        self.add_move_items(&target, &mut items, &mut disabled);
        if !items
            .iter()
            .any(|item| matches!(item, MenuItem::SendToChannel | MenuItem::Stop))
        {
            return false;
        }
        self.hover = None;
        self.context_menu = Some(ContextMenu::new(target, items, anchor).with_disabled(disabled));
        self.ticks.redraw = true;
        true
    }

    /// A right click on the grid's chat at a screen cell: the menu of the
    /// sent message or the plan card's to-do there. Returns whether one
    /// opened; elsewhere the chat's text menu opens instead.
    pub(in crate::app) fn open_chat_block_menu_at(&mut self, column: u16, row: u16) -> bool {
        if self.terminal_pane() || self.detail.view.is_some() {
            return false;
        }
        let Some(area) = self
            .areas
            .chat_text
            .filter(|a| contains(Some(*a), column, row))
        else {
            return false;
        };
        let line = self.chat.first_line + usize::from(row - area.y);
        let Some((block, within, laid)) = self.chat.chat_lines.block_at(line) else {
            return false;
        };
        let at = Position::new(column, row);
        if self.user_message(block).is_some() {
            let copy = self.grid_copy();
            return self.open_sent_menu(block, copy, at);
        }
        let todo =
            (self.plan_card_of(block)).and_then(|card| card.todo_at_row(&laid.lines, within));
        todo.is_some_and(|todo| self.open_plan_todo_at(block, todo, at))
    }

    /// The menu of the message the user sent, `message`, copying `copy`.
    fn open_sent_menu(
        &mut self,
        message: u64,
        copy: Option<super::ChatCopy>,
        at: Position,
    ) -> bool {
        // Reply and Copy are there as in the chat's text menu, Reply
        // first and Copy greyed with nothing selected.
        let disabled = copy
            .is_none()
            .then_some(MenuItem::Copy)
            .into_iter()
            .collect();
        let reply = self.reply_to_block(message);
        let items = (reply.as_ref().map(|_| MenuItem::Reply).into_iter())
            .chain([MenuItem::Copy])
            .collect();
        let target = MenuTarget::Sent {
            message,
            copy,
            reply,
        };
        self.open_move_menu(target, (items, disabled), at)
    }

    /// The menu of to-do `todo` of message `message`'s plan card.
    fn open_plan_todo_at(&mut self, message: u64, todo: usize, at: Position) -> bool {
        let target = MenuTarget::PlanTodo { message, todo };
        self.open_move_menu(target, (Vec::new(), Vec::new()), at)
    }

    /// The plan card message `id` of the chat shows as, if any.
    fn plan_card_of(&self, id: u64) -> Option<PlanCard> {
        let message = (self.messages.iter()).find(|m| m.version().0 == id)?;
        match message.activity_step()? {
            Activity::Tool(step) => PlanCard::of(step),
            Activity::Thinking(_) => None,
        }
    }

    /// A right click on block `block` of the chat a front end draws
    /// itself, at screen cell `column`, `row`: the menu of the message the
    /// user sent there (Reply, Copy of `selected`, Stop, Send to channel).
    /// Returns whether one opened; on any other block the front end opens
    /// the chat's text menu.
    pub fn open_chat_message_menu(
        &mut self,
        block: u64,
        (column, row): (u16, u16),
        selected: Option<String>,
    ) -> bool {
        if !matches!(self.state(), AppState::Idle | AppState::Processing)
            || self.user_message(block).is_none()
        {
            return false;
        }
        let copy = selected
            .filter(|text| !text.is_empty())
            .map(super::ChatCopy::Text);
        self.open_sent_menu(block, copy, Position::new(column, row))
    }

    /// A right click on to-do `todo` of the plan card that is block
    /// `block` of the chat a front end draws itself, at screen cell
    /// `column`, `row`: its menu (Stop, Send to channel), when its agent's
    /// list holds it. Returns whether one opened.
    pub fn open_plan_todo_menu(
        &mut self,
        block: u64,
        todo: usize,
        (column, row): (u16, u16),
    ) -> bool {
        if !matches!(self.state(), AppState::Idle | AppState::Processing) {
            return false;
        }
        self.open_plan_todo_at(block, todo, Position::new(column, row))
    }

    /// The menu of the queued message the queue panel's keys have
    /// selected, at its row: so the menu and its submenu are reached
    /// without a pointer. Returns whether one opened.
    pub(in crate::app) fn open_selected_queued_menu(&mut self) -> bool {
        let Some((id, anchor)) = self.selected_queued_spot() else {
            return false;
        };
        self.open_dock_menu(super::super::DockRow::Queued(id), anchor)
    }
}
