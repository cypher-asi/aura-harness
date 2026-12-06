//! The text menu: one right-click menu for text, shared by every place
//! that holds some. It offers what can be done with text there, each item
//! enabled only when it applies; another place gets it by adding a
//! [`TextTarget`].
//!
//! - In the input box (and a sign-in or integration prompt typed there):
//!   Cut, Copy, Paste and Select all. Cut and Copy need a selection, and
//!   a masked input (a password, a code, a secret key) never gives its
//!   text to them. Paste is always on: the clipboard is read only once it
//!   is picked, and an empty one says so; it is greyed out only when the
//!   clipboard is known to hold nothing ([`crate::clipboard::peek`],
//!   asked once as the menu opens). Select all needs text that is not
//!   all selected already.
//! - In a single-line field (a list's search, a group being renamed, a
//!   text field of the channel form): the same four, by the same rules,
//!   acting on that field.
//! - In the chat: Reply, on a message (see `app/reply/`), then Copy, of
//!   what was selected when the menu opened. The selection, and the
//!   quote Reply starts, are kept in the menu's target: every key drops
//!   the screen's selection before the menu sees it, and the chat may
//!   change while the menu is open. On the TERMINAL tab, no Reply, and
//!   Paste too, into its prompt (`app/paste_routes.rs`).
//!
//! A right click on a web link in the chat still copies the link, and on
//! a row of a list opens the row's own menu; the text menu is what a
//! right click on text opens otherwise.

use super::{ContextMenu, MenuItem, MenuTarget};
use crate::app::agent_views::input_is_prompt_answer;
use crate::app::{contains, App, AppState, Pane, Selection};
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;

/// What a text menu was opened on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TextTarget {
    /// The input box: Cut, Copy, Paste and Select all
    Input,
    /// The chat: Reply, when it opened on a message, and Copy, of what
    /// was selected when it opened
    Chat {
        copy: Option<ChatCopy>,
        /// What Reply quotes; `None` off a message
        reply: Option<Box<aura_ui::reply::ReplyTo>>,
    },
    /// A single-line field: Cut, Copy, Paste and Select all
    Field(crate::app::FieldId),
}

/// What of the chat a text menu copies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChatCopy {
    /// A selection of the screen's cells, put back and copied after the
    /// next frame
    Grid(Selection),
    /// Text the front end selected in the chat it draws itself
    Text(String),
}

/// What a text menu's `item` reads.
pub(super) const fn label(item: MenuItem) -> &'static str {
    match item {
        MenuItem::Cut => "Cut",
        MenuItem::Copy => "Copy",
        MenuItem::Paste => "Paste",
        MenuItem::Reply => "Reply",
        _ => "Select all",
    }
}

impl App {
    /// The items a text menu on `target` shows, and those of them that do
    /// nothing there.
    fn text_items(&mut self, target: &TextTarget) -> (Vec<MenuItem>, Vec<MenuItem>) {
        let offers: Vec<(MenuItem, bool)> = match target {
            TextTarget::Field(id) => {
                let copyable = self.field_selection(*id).is_some() && !self.field_is_secret(*id);
                let all = self.field_all_selected(*id);
                let pasteable = self.peek_clipboard() != crate::clipboard::Peek::Empty;
                vec![
                    (MenuItem::Cut, copyable),
                    (MenuItem::Copy, copyable),
                    (MenuItem::Paste, pasteable),
                    (MenuItem::SelectAll, !all),
                ]
            }
            TextTarget::Input => {
                let copyable = self.input_selection().is_some() && !self.input_is_masked();
                let all = self.input.text.is_empty() || self.input_all_selected();
                let pasteable = self.peek_clipboard() != crate::clipboard::Peek::Empty;
                vec![
                    (MenuItem::Cut, copyable),
                    (MenuItem::Copy, copyable),
                    (MenuItem::Paste, pasteable),
                    (MenuItem::SelectAll, !all),
                ]
            }
            // The TERMINAL tab pastes into its prompt from anywhere in it.
            TextTarget::Chat { copy, .. } if self.terminal_pane() => {
                let pasteable = self.peek_clipboard() != crate::clipboard::Peek::Empty;
                vec![
                    (MenuItem::Copy, copy.is_some()),
                    (MenuItem::Paste, pasteable),
                ]
            }
            TextTarget::Chat { copy, reply } => (reply.as_ref().map(|_| (MenuItem::Reply, true)))
                .into_iter()
                .chain([(MenuItem::Copy, copy.is_some())])
                .collect(),
        };
        let disabled = (offers.iter())
            .filter(|(_, enabled)| !enabled)
            .map(|&(item, _)| item)
            .collect();
        (offers.into_iter().map(|(item, _)| item).collect(), disabled)
    }

    /// Open the text menu on `target` at `anchor`.
    pub(in crate::app) fn open_text_menu(&mut self, target: TextTarget, anchor: Position) {
        let (items, disabled) = self.text_items(&target);
        self.hover = None;
        self.context_menu =
            Some(ContextMenu::new(MenuTarget::Text(target), items, anchor).with_disabled(disabled));
    }

    /// A right click in the chat the front end draws itself, at screen
    /// cell `column`, `row`, over `block` of its doc: the chat's text
    /// menu there, replying to the block when it is a message and copying
    /// `selected`, the text selected in it, if any.
    pub fn open_chat_text_menu(
        &mut self,
        (column, row): (u16, u16),
        block: Option<u64>,
        selected: Option<String>,
    ) {
        if !matches!(self.state(), AppState::Idle | AppState::Processing) {
            return;
        }
        let copy = selected.filter(|text| !text.is_empty()).map(ChatCopy::Text);
        let reply = block.and_then(|block| self.reply_to_block(block));
        self.open_text_menu(TextTarget::Chat { copy, reply }, Position::new(column, row));
        self.ticks.redraw = true;
    }

    /// Run `item` of a text menu opened on `target`.
    pub(super) fn run_text_item(&mut self, item: MenuItem, target: TextTarget) {
        match (target, item) {
            (TextTarget::Input, MenuItem::Cut) => {
                self.cut_input_selection();
            }
            (TextTarget::Input, MenuItem::Copy) => {
                self.copy_input_selection();
            }
            (TextTarget::Input | TextTarget::Chat { .. }, MenuItem::Paste) => self.request_paste(),
            (TextTarget::Input, MenuItem::SelectAll) => self.select_all_input(),
            (
                TextTarget::Chat {
                    reply: Some(reply), ..
                },
                MenuItem::Reply,
            ) => self.start_reply(*reply),
            (
                TextTarget::Chat {
                    copy: Some(ChatCopy::Grid(selection)),
                    ..
                },
                MenuItem::Copy,
            ) => {
                self.select.selection = Some(selection);
                self.select.copy_requested = true;
                self.ticks.redraw = true;
            }
            (
                TextTarget::Chat {
                    copy: Some(ChatCopy::Text(text)),
                    ..
                },
                MenuItem::Copy,
            ) => {
                self.copy_chat_text(text);
            }
            (TextTarget::Field(id), item) => self.run_field_item(id, item),
            _ => {}
        }
    }

    /// Run `item` of a text menu opened on field `id`.
    fn run_field_item(&mut self, id: crate::app::FieldId, item: MenuItem) {
        match item {
            MenuItem::Cut => {
                self.cut_field_selection(id);
            }
            MenuItem::Copy => {
                self.copy_field_selection(id);
            }
            MenuItem::Paste => {
                self.focus_field(id);
                self.request_paste();
            }
            MenuItem::SelectAll => {
                self.focus_field(id);
                self.select_all_field(id);
            }
            _ => {}
        }
    }

    /// Whether the open menu is a text menu on a field of a dialog
    /// (`form_modal`), which is a modal: that menu takes keys and the
    /// pointer before the dialog does.
    pub(crate) fn menu_over_form(&self) -> bool {
        matches!(
            self.context_menu.as_ref().map(|menu| &menu.target),
            Some(MenuTarget::Text(TextTarget::Field(
                crate::app::FieldId::Form(_)
            )))
        ) && self.form.is_some()
    }

    /// Whether a menu may be open: any while the chat is idle or busy,
    /// the input's text menu while a prompt's answer is typed there, and
    /// a dialog field's while the dialog is open.
    pub(crate) fn context_menu_allowed(&self) -> bool {
        if self.menu_over_form() {
            return true;
        }
        if matches!(self.state(), AppState::Idle | AppState::Processing) {
            return true;
        }
        input_is_prompt_answer(self.chat_state)
            && (self.context_menu.as_ref())
                .is_some_and(|menu| menu.target == MenuTarget::Text(TextTarget::Input))
    }

    /// A right click copies a link or opens a menu (see
    /// `right_click_takes`), or opens the text menu of the input box or
    /// the chat. Returns whether it did any of them.
    pub(in crate::app) fn right_click(&mut self, column: u16, row: u16) -> bool {
        let at = Position::new(column, row);
        if self.right_click_takes(column, row) {
            self.clear_selection();
            self.hover = None;
            return true;
        }
        if contains(self.areas.input, column, row) {
            self.clear_selection();
            self.open_text_menu(TextTarget::Input, at);
            return true;
        }
        if self.open_dock_row_menu(column, row) {
            return true;
        }
        let on_chat =
            self.panel_at(column, row) == Some(Pane::Chat) && !self.on_notice(column, row);
        if on_chat && self.open_chat_block_menu_at(column, row) {
            return true;
        }
        // The rows docked under the chat offer the chat's menu: Copy.
        if !on_chat && !self.dock_text_at(column, row) {
            return false;
        }
        // The selection stays on screen while the menu is open.
        let copy = (self.select.selection.clone())
            .filter(|selection| !selection.is_empty())
            .map(ChatCopy::Grid);
        let reply = (on_chat.then(|| self.chat_block_at(column, row)))
            .flatten()
            .and_then(|block| self.reply_to_block(block));
        self.open_text_menu(TextTarget::Chat { copy, reply }, at);
        true
    }

    /// The pointer while a prompt waits: the panels wait with it, but
    /// the input's text is selected as in the chat, and its text menu
    /// works, opened by a right click in the box. Returns whether the
    /// input or its menu took the event.
    pub(in crate::app) fn prompt_mouse(&mut self, mouse: MouseEvent) -> bool {
        if !input_is_prompt_answer(self.chat_state) {
            return false;
        }
        if self.context_menu.is_some() {
            self.context_menu_mouse(mouse.kind, mouse.column, mouse.row);
            return true;
        }
        let in_box = contains(self.areas.input, mouse.column, mouse.row);
        if mouse.kind == MouseEventKind::Down(MouseButton::Right) && in_box {
            self.open_text_menu(TextTarget::Input, Position::new(mouse.column, mouse.row));
            return true;
        }
        self.input_drag_mouse(mouse) || self.press_input(mouse)
    }
}
