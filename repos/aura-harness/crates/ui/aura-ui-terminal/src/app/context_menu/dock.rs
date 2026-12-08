//! The menu of a row docked under the chat: an item of the to-do drawer
//! or an entry of the queued-messages panel. A right click on one opens
//! it there with Copy first while text is selected (as the chat's text
//! menu does), then Edit and Delete:
//!
//! - A queued entry: Edit loads the message into the input, as its `✎`
//!   does, and only a message the user may edit has it; Delete asks for
//!   `y` before removing the entry. One that started meanwhile is not
//!   removed, and the session says so.
//! - A to-do with an id on its agent's list: Edit opens EDIT TO-DO on its
//!   text (`form_modal/todo.rs`), Delete takes it off the list. Either
//!   shows at once and goes to the agent as [`UiEvent::EditTodo`]; the
//!   list the agent sends back settles it.
//!
//! A merge of the drawer, an item with no id and the drawer's other rows
//! keep the chat's text menu. The labels end in no "…", and the menu is
//! sized by the shared menu component, as every right-click menu is.

use super::text::{ChatCopy, TextTarget};
use super::{ContextMenu, MenuItem, MenuTarget};
use crate::app::form_modal::{FormKind, TodoForm};
use crate::app::queue_panel::QueueSpot;
use crate::app::todo_drawer::TodoHit;
use crate::app::App;
use crate::app::NotificationType;
use crate::events::{TodoChange, TodoEdit, UiEvent};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Position;

/// Characters of a row's text its confirmation quotes.
const QUOTED_CHARS: usize = 48;

/// A row docked under the chat that has a menu of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DockRow {
    /// An item of the to-do drawer, by its id on its agent's list
    Todo { id: String },
    /// An entry of the queued-messages panel, by its id
    Queued(u64),
}

/// What an item of a docked row's menu reads.
pub(super) const fn label(item: MenuItem) -> &'static str {
    match item {
        MenuItem::Copy => "Copy",
        MenuItem::Edit => "Edit",
        MenuItem::SendToChannel => "Send to channel",
        _ => "Delete",
    }
}

impl MenuTarget {
    /// Whether the menu was opened on a row docked under the chat.
    pub(crate) const fn is_dock(&self) -> bool {
        matches!(self, Self::Dock { .. })
    }
}

/// The first line of `text`, cut to [`QUOTED_CHARS`].
fn quoted(text: &str) -> String {
    let line = (text.lines())
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default()
        .trim();
    if line.chars().count() <= QUOTED_CHARS {
        return line.to_string();
    }
    let cut: String = line.chars().take(QUOTED_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

impl App {
    /// The docked row with a menu at a screen cell, and whether it can be
    /// edited.
    fn dock_row_at(&self, column: u16, row: u16) -> Option<(DockRow, bool)> {
        if let Some(QueueSpot::Row { id, .. }) = self.queue_spot_at(column, row) {
            let editable = (self.queue().iter()).any(|item| item.id == id && item.editable);
            return Some((DockRow::Queued(id), editable));
        }
        match self.todo_hit_at(column, row)? {
            TodoHit::Item { id: Some(id), .. } => Some((DockRow::Todo { id: id.clone() }, true)),
            _ => None,
        }
    }

    /// A right click on a docked row with a menu: its menu there. Returns
    /// whether one opened.
    pub(in crate::app) fn open_dock_row_menu(&mut self, column: u16, row: u16) -> bool {
        let Some((target, _)) = self.dock_row_at(column, row) else {
            return false;
        };
        self.open_dock_menu(target, Position::new(column, row))
    }

    /// The menu of docked row `row` at `anchor`: Copy while text is
    /// selected, Edit where it can be edited, Send to channel for a
    /// queued message when there is a channel to send it to, Delete.
    pub(in crate::app) fn open_dock_menu(&mut self, row: DockRow, anchor: Position) -> bool {
        let editable = match &row {
            DockRow::Queued(id) => {
                (self.queue().iter()).any(|item| item.id == *id && item.editable)
            }
            DockRow::Todo { .. } => true,
        };
        // The selection stays on screen while the menu is open.
        let copy = (self.select.selection.clone())
            .filter(|selection| !selection.is_empty())
            .map(ChatCopy::Grid);
        let mut items: Vec<MenuItem> = (copy.as_ref().map(|_| MenuItem::Copy).into_iter())
            .chain(editable.then_some(MenuItem::Edit))
            .collect();
        let target = MenuTarget::Dock { row, copy };
        let mut disabled = Vec::new();
        self.add_move_items(&target, &mut items, &mut disabled);
        items.push(MenuItem::Delete);
        self.hover = None;
        self.context_menu = Some(ContextMenu::new(target, items, anchor).with_disabled(disabled));
        true
    }

    /// The id of the queued entry the queue panel's keys selected, and
    /// the cell its menu opens at: its row's start.
    pub(in crate::app) fn selected_queued_spot(&self) -> Option<(u64, Position)> {
        let id = self.queue().get(self.queue_selected()?)?.id;
        let area = (self.queue_areas().rows.iter()).find(|row| row.id == id)?;
        Some((id, Position::new(area.row.x, area.row.y)))
    }

    /// Run `item` of a docked row's menu on `row`.
    pub(super) fn run_dock_item(&mut self, item: MenuItem, row: DockRow, copy: Option<ChatCopy>) {
        match (item, row) {
            (MenuItem::Copy, _) => {
                let target = TextTarget::Chat { copy, reply: None };
                self.run_text_item(MenuItem::Copy, target);
            }
            (MenuItem::Edit, DockRow::Queued(id)) => self.start_queue_edit(id),
            (MenuItem::Edit, DockRow::Todo { id }) => self.ask_todo_edit(id),
            (MenuItem::Delete, DockRow::Queued(id)) => self.request_queue_delete(id),
            (MenuItem::Delete, DockRow::Todo { id }) => {
                if !self
                    .hud
                    .todos
                    .iter()
                    .any(|todo| todo.id.as_ref() == Some(&id))
                {
                    return;
                }
                let edit = TodoEdit {
                    agent_id: self.active_agent_id.clone(),
                    todo_id: id,
                    change: TodoChange::Delete,
                };
                if self.try_send_event(UiEvent::EditTodo(edit.clone())) {
                    self.note_todo_edit(&edit);
                } else {
                    self.notifications.show(Some((
                        "Could not send the to-do deletion".to_string(),
                        NotificationType::Warning,
                    )));
                }
            }
            _ => {}
        }
    }

    /// Ask whether to delete the queued message, naming it.
    fn request_queue_delete(&mut self, id: u64) {
        let Some(item) = self.queue().iter().find(|item| item.id == id) else {
            return;
        };
        let quoted = quoted(&item.text);
        self.notifications.show(Some((
            format!("Delete queued message \"{quoted}\"? Press y to confirm"),
            NotificationType::Warning,
        )));
        self.pending.delete_queued = Some((self.active_agent_id.clone(), id));
    }

    /// Confirm only for the agent whose queue the menu was opened on.
    pub(in crate::app) fn handle_pending_queue_delete(&mut self, key: KeyEvent) -> bool {
        let Some((owner, id)) = self.pending.delete_queued.take() else {
            return false;
        };
        if !matches!(key.code, KeyCode::Char('y' | 'Y')) || owner != self.active_agent_id {
            self.notifications
                .show(Some(("Cancelled".to_string(), NotificationType::Warning)));
            return true;
        }
        self.notifications.show(None);
        self.remove_queued(id);
        true
    }

    /// Open EDIT TO-DO on to-do `id` of the list on screen.
    fn ask_todo_edit(&mut self, id: String) {
        let Some(todo) = (self.hud.todos.iter()).find(|todo| todo.id.as_deref() == Some(&id))
        else {
            return;
        };
        let form = TodoForm::new(self.active_agent_id.clone(), id, todo.own_content());
        self.open_form_dialog(FormKind::Todo(form));
    }

    /// Show `edit` on the list on screen ahead of the agent's answer.
    pub(in crate::app) fn note_todo_edit(&mut self, edit: &TodoEdit) {
        if edit.agent_id != self.active_agent_id {
            return;
        }
        let mut todos = self
            .hud
            .unfiltered_todos
            .as_ref()
            .unwrap_or(&self.hud.todos)
            .clone();
        match &edit.change {
            TodoChange::Delete => {
                self.hud.todo_deletes.insert(edit.todo_id.clone(), false);
                self.drop_todo_drawer_hover();
                self.set_todo_item_hits(Vec::new());
                if self.select.docked {
                    self.clear_selection();
                }
            }
            TodoChange::Content(text) => {
                if let Some(todo) = todos
                    .iter_mut()
                    .find(|todo| todo.id.as_ref() == Some(&edit.todo_id))
                {
                    // What only the user can do for it stays after its text.
                    let own = todo.own_content().len();
                    let rest = todo.content.get(own..).unwrap_or_default();
                    todo.content = format!("{}{rest}", text.trim());
                }
            }
        }
        self.project_todos(todos);
        self.ticks.redraw = true;
    }
}
