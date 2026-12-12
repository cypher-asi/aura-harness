//! The pointer over the chat the window draws itself
//! (`docs/desktop-native-chat.md`, phase 6): what is under it lights
//! up and sets the cursor, a right click opens the chat's text menu
//! (Reply on a message, Copy), and a click on a link, a copy button, a group
//! of steps, an attachment or a plan card goes to the App as a `ChatAction`, which
//! keeps the App's rules (only web and mail links open; a file is shown
//! in its folder, never run); a group of steps then folds open or shut
//! over a turn (`chat/fold.rs`). Over the chat the terminal UI hears
//! nothing of the pointer: its cells there are blank, and its hit tables
//! are for rows the window does not draw. Menus drawn over the chat are
//! outside what the chat covers and still get the pointer.

use super::super::Shell;
use crate::chat::hits::ChatHit;
use crate::geom::Point;
use crate::tab_bar;
use aura_ui_terminal::view::chat::ChatAction;
use std::time::Instant;
use winit::event::MouseButton;
use winit::window::CursorIcon;

impl Shell {
    /// `in_grid` as a point of the window, as the chat is painted.
    pub(super) fn chat_point(&self, in_grid: Point) -> Point {
        Point::new(in_grid.x, in_grid.y + tab_bar::height(&self.metrics))
    }

    /// Whether `in_grid` is over the chat the window draws, where no popup
    /// covers it and its scrollbar does not take the pointer.
    pub(super) fn over_chat(&self, in_grid: Point) -> bool {
        let tui = &self.tabs.front().tui;
        let cell = self.cell_at(in_grid);
        tui.chat_view().is_some()
            && self.on_overlay(in_grid).is_none()
            && self.painter.chat().covers(self.chat_point(in_grid))
            && !tui.on_scrollbar(cell.x, cell.y)
    }

    /// What of the chat is at `in_grid`.
    pub(super) fn chat_hit(&self, in_grid: Point) -> Option<ChatHit> {
        self.painter.chat().hit(self.chat_point(in_grid))
    }

    /// The pointer moved to `in_grid` with no button down: over the chat
    /// it lights what is under it. Returns whether the chat took it. Only
    /// a change in what is lit asks for a frame: moving over plain text
    /// changes at most the cursor, which the window sets on its own.
    pub(super) fn point_chat(&mut self, in_grid: Point) -> bool {
        if !self.over_chat(in_grid) {
            self.dirty |= lit(self.pointer.chat_hover.take()).is_some();
            return false;
        }
        let hit = self.chat_hit(in_grid);
        let was = std::mem::replace(&mut self.pointer.chat_hover, hit);
        self.dirty |= lit(was) != lit(hit);
        self.dirty |= self.tabs.front_mut().tui.clear_hover();
        self.pointer.cell = Some(self.cell_at(in_grid));
        true
    }

    /// A press of `button` at `in_grid` at `now`: over the chat a left
    /// click on what does something does it, and one on text starts
    /// selecting it; a right click opens the chat's text menu. Returns
    /// whether the chat took the press.
    pub(super) fn press_chat(&mut self, in_grid: Point, button: MouseButton, now: Instant) -> bool {
        if !self.over_chat(in_grid) {
            return false;
        }
        match button {
            MouseButton::Left => self.dirty |= self.tabs.front_mut().tui.close_context_menu(),
            MouseButton::Right => {
                self.open_chat_menu(in_grid);
                return true;
            }
            _ => return false,
        }
        if self.press_code_thumb(in_grid) {
            self.clear_chat_selection();
        } else if let Some(action) = self.chat_hit(in_grid).and_then(ChatHit::action) {
            self.clear_chat_selection();
            let done = self.tabs.front_mut().tui.chat_action(action);
            // A block that opened or closed folds with the motion: a group
            // of steps or a step from its first row, an inbox message, a
            // plan card, or the block of the running thought or tool call.
            // A row further down switches at once: the motion grows and
            // cuts a block from its first row's arrow.
            if let (
                true,
                ChatAction::ToggleGroup { block }
                | ChatAction::ToggleRow { block, row: 0 }
                | ChatAction::TogglePlan { block }
                | ChatAction::ToggleThought { block }
                | ChatAction::ToggleRunningTool { block },
            ) = (done, action)
            {
                self.painter.chat_mut().fold(block);
            }
            self.dirty = true;
        } else {
            self.select_chat_from(in_grid, now);
        }
        self.pointer.chat_press = true;
        self.pointer.left_down = true;
        true
    }

    /// The chat's text menu at `in_grid`: Reply, on a message, and Copy,
    /// copying what is selected in the chat, if anything; else, on a
    /// link, the whole address it goes to, which a notice may show short.
    /// On an agent's code or avatar it is that agent's menu instead, and
    /// on a message the user sent or a plan card's to-do the menu with
    /// "Send to channel" (Reply first on the message).
    fn open_chat_menu(&mut self, in_grid: Point) {
        // The menu goes where the pointer is painted, not on the slid
        // line under it.
        let cell = self.painted_cell(in_grid);
        if let Some(agent) = self.chat_agent_at(in_grid) {
            let tui = &mut self.tabs.front_mut().tui;
            if tui.open_agent_menu(&agent, cell.x, cell.y) {
                self.dirty = true;
                return;
            }
        }
        if self.open_chat_block_menu(in_grid, (cell.x, cell.y)) {
            self.dirty = true;
            return;
        }
        let selected = self
            .chat_selection_text()
            .or_else(|| self.chat_link_url(in_grid));
        let block = self.painter.chat().block_at(self.chat_point(in_grid));
        let tui = &mut self.tabs.front_mut().tui;
        tui.open_chat_text_menu((cell.x, cell.y), block, selected);
        self.dirty = true;
    }

    /// The menu of what "Send to channel" moves at `in_grid`, opened at
    /// `cell`: a to-do of a plan card, or a message the user sent (its
    /// selected text copied). Returns whether one opened.
    fn open_chat_block_menu(&mut self, in_grid: Point, cell: (u16, u16)) -> bool {
        match self.chat_hit(in_grid) {
            Some(ChatHit::PlanTodo { block, index }) => {
                let tui = &mut self.tabs.front_mut().tui;
                tui.open_plan_todo_menu(block, index, cell)
            }
            Some(ChatHit::Text { block, .. } | ChatHit::Link { block, .. }) => {
                let selected = self.chat_selection_text();
                let tui = &mut self.tabs.front_mut().tui;
                tui.open_chat_message_menu(block, cell, selected)
            }
            _ => false,
        }
    }

    /// The agent whose code or avatar is the chat's link at `in_grid`.
    fn chat_agent_at(&self, in_grid: Point) -> Option<String> {
        let ChatHit::Link { block, link } = self.chat_hit(in_grid)? else {
            return None;
        };
        let view = self.tabs.front().tui.chat_view()?;
        let block = view.doc.blocks.iter().find(|shown| shown.id == block)?;
        let url = block.links.get(link)?;
        aura_ui_terminal::agent_link_id(url).map(str::to_string)
    }

    /// Where the chat's link at `in_grid` goes, if one is there, as a
    /// copy of it reads: a file's link as its path.
    fn chat_link_url(&self, in_grid: Point) -> Option<String> {
        let ChatHit::Link { block, link } = self.chat_hit(in_grid)? else {
            return None;
        };
        let view = self.tabs.front().tui.chat_view()?;
        let block = view.doc.blocks.iter().find(|shown| shown.id == block)?;
        let url = block.links.get(link)?;
        // A channel's mention opens its channel; its link is not an address.
        if aura_ui::channel_mention::channel_id(url).is_some() {
            return None;
        }
        Some(aura_ui_terminal::link_copy_text(url))
    }

    /// A left press at `in_grid` on an image's token in the input's text
    /// opens the image, as a press on its thumbnail does, and the cursor
    /// stays where it was. Returns whether one opened.
    pub(super) fn press_input_token(&mut self, in_grid: Point) -> bool {
        if self.on_overlay(in_grid).is_some() {
            return false;
        }
        let at = self.chat_point(in_grid);
        let Some(chars) = self.painter.chat().input().chip_at(at) else {
            return false;
        };
        let opened = self.tabs.front_mut().tui.open_input_token(chars);
        self.dirty |= opened;
        opened
    }

    /// Whether the pointer is over an image's token in the input's text,
    /// which a click opens.
    pub(super) fn over_input_token(&self) -> bool {
        let Some(in_grid) = self
            .pointer
            .on_grid
            .filter(|&at| self.on_overlay(at).is_none())
        else {
            return false;
        };
        let at = self.chat_point(in_grid);
        let chip = self.painter.chat().input().chip_at(at);
        chip.is_some_and(|chars| self.tabs.front().tui.input_token_at(chars).is_some())
    }

    /// The left button came up after a press the chat took: what it
    /// selected is copied, as a selection of the grid's cells is. Returns
    /// whether there was one.
    pub(super) fn release_chat(&mut self) -> bool {
        if !std::mem::take(&mut self.pointer.chat_press) {
            return false;
        }
        self.dirty |= self.pointer.code_drag.take().is_some();
        self.end_chat_drag();
        self.copy_chat_selection();
        self.pointer.left_down = false;
        true
    }

    /// After a drag the chat took is let go: what is under the pointer
    /// is worked out again, as a move there would, so it lights and sets
    /// the cursor (a link's hand, a tab, an edge) without waiting for the
    /// next motion.
    pub(super) fn rehover(&mut self) {
        // Off the chat nothing of it is under the pointer any more.
        self.dirty |= lit(self.pointer.chat_hover.take()).is_some();
        let Some(in_grid) = self.pointer.on_grid else {
            return;
        };
        // The terminal UI hears of the cell anew, to light what is there.
        self.pointer.cell = None;
        self.pointer_moved(self.chat_point(in_grid));
    }

    /// The link of the chat the window draws under the pointer, by its
    /// block and its index there, which the chat underlines.
    pub(in crate::shell) fn chat_link_hover(&self) -> Option<(u64, usize)> {
        match self.pointer.chat_hover? {
            ChatHit::Link { block, link } => Some((block, link)),
            _ => None,
        }
    }

    /// The plan card of the chat the window draws under the pointer, on
    /// its chevron or anywhere else, by its block, which the chat lights
    /// with the hover fill.
    pub(in crate::shell) fn chat_plan_hover(&self) -> Option<u64> {
        match self.pointer.chat_hover? {
            ChatHit::Plan { block }
            | ChatHit::PlanFold { block }
            | ChatHit::PlanTodo { block, .. } => Some(block),
            _ => None,
        }
    }

    /// The attachment of the chat the window draws under the pointer, by
    /// its block and its index there, which the chat lights when it is
    /// an image.
    pub(in crate::shell) fn chat_image_hover(&self) -> Option<(u64, usize)> {
        match self.pointer.chat_hover? {
            ChatHit::Attachment { block, index } => Some((block, index)),
            _ => None,
        }
    }

    /// The cursor over the chat: a hand on what a click does something
    /// with, the text cursor on text.
    pub(super) fn chat_cursor(&self) -> Option<CursorIcon> {
        match self.pointer.chat_hover? {
            ChatHit::Text { .. } => Some(CursorIcon::Text),
            _ => Some(CursorIcon::Pointer),
        }
    }
}

/// What of `hit` is drawn lit: a link or a button, never text.
fn lit(hit: Option<ChatHit>) -> Option<ChatHit> {
    hit.filter(|hit| hit.lights())
}
