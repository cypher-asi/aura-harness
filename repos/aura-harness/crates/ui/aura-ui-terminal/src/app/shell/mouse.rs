//! The pointer in the shell: the dock's cells take hover and clicks
//! wherever they are, and while Profile or Settings is in front every
//! event is theirs: a click picks an area or works a row, and the wheel
//! picks the area or row above or below.

use super::{App, ScreenFocus, ShellApp, ShellHover, Step};
use crate::app::contains;
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

impl App {
    /// What takes the pointer before the panels, after a modal: the
    /// mention picker drawn over the chat, the reply card's close button
    /// (`app/reply`), a channel
    /// group's name being edited, a list's search row, then the dock and Profile or Settings,
    /// then an open workflow or an integration's page. Returns whether one took it.
    pub(in crate::app) fn mouse_before_panels(&mut self, mouse: MouseEvent) -> bool {
        // An open menu takes what is on it, later: a pick there must not
        // end the rename or the search it acts on first.
        if self.on_context_menu(mouse.column, mouse.row) {
            return false;
        }
        self.mention_menu_mouse(mouse)
            || self.reply_card_mouse(mouse)
            || self.group_rename_mouse(mouse)
            || self.list_search_mouse(mouse)
            || self.shell_mouse(mouse)
            || self.workflow_mouse(mouse)
            || self.integration_page_mouse(mouse)
    }

    /// Handle `mouse` when it is the shell's: over the dock, or anywhere
    /// while Profile or Settings is in front. Returns whether it was.
    pub(in crate::app) fn shell_mouse(&mut self, mouse: MouseEvent) -> bool {
        let (column, row) = (mouse.column, mouse.row);
        let home = self.shell.app.is_home();
        if let Some(app) = self.dock_app_at(column, row) {
            self.hover = None;
            self.shell.hover = Some(ShellHover::Dock(app));
            if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
                self.switch_shell_app(app);
                self.shell.hover = Some(ShellHover::Dock(app));
            }
            return true;
        }
        self.shell.hover = None;
        if home {
            return false;
        }
        if contains(self.areas.side_toggle, column, row) {
            // The header's hamburger is over every app.
            self.hover = Some(crate::app::HoverTarget::SideToggle);
            if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
                self.toggle_side_column();
            }
            return true;
        }
        self.hover = None;
        if self.notes_drag_mouse(mouse.kind, column, row) {
            return true;
        }
        if self.shell.app == ShellApp::Notes && self.note_mouse(mouse.kind, column, row) {
            return true;
        }
        if self.shell.app == ShellApp::Notes && contains(self.shell.notes.side.area, column, row) {
            if mouse.kind == MouseEventKind::Down(MouseButton::Left)
                && self.shell.notes.note.is_some()
            {
                self.shell.notes.focus = crate::app::notes::NotesFocus::Sidekick;
                self.request_redraw();
            }
            // The note's chat there takes the rest as the Chat panel does:
            // the wheel, links, folds and its input box.
            return !self.sidekick_chat_shown();
        }
        self.shell.hover = self.shell_target(column, row);
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => self.click_shell(column, row),
            MouseEventKind::ScrollUp => self.wheel_shell(column, false),
            MouseEventKind::ScrollDown => self.wheel_shell(column, true),
            _ => {}
        }
        true
    }

    /// A press on a note or folder in Notes' list, or a drag of one held
    /// anywhere (`app/notes/drag.rs`): whether it took the pointer.
    fn notes_drag_mouse(&mut self, kind: MouseEventKind, column: u16, row: u16) -> bool {
        let index = match self.shell_target(column, row) {
            Some(ShellHover::Area(index)) => Some(index),
            _ => None,
        };
        let taken = self.notes_list_drag(kind, index);
        if taken {
            self.shell.hover = index.map(ShellHover::Area);
        }
        taken
    }

    /// The area or row at a screen cell.
    fn shell_target(&self, column: u16, row: u16) -> Option<ShellHover> {
        let areas = &self.shell.areas;
        let at = |rows: &[(ratatui::layout::Rect, usize)]| {
            rows.iter()
                .find(|&&(rect, _)| contains(Some(rect), column, row))
                .map(|&(_, index)| index)
        };
        at(&areas.list)
            .map(ShellHover::Area)
            .or_else(|| at(&areas.page).map(ShellHover::Row))
    }

    fn click_shell(&mut self, column: u16, row: u16) {
        match self.shell_target(column, row) {
            Some(ShellHover::Area(index)) if self.shell.app == ShellApp::Notes => {
                self.click_notes_row(index);
            }
            Some(ShellHover::Area(area)) => {
                self.pick_shell_area(area);
                if let Some(screen) = self.shell_screen_mut() {
                    screen.focus = ScreenFocus::List;
                }
            }
            Some(ShellHover::Row(index)) if self.shell.app == ShellApp::Dev => {
                self.pick_feed_entry(index);
            }
            Some(ShellHover::Row(index)) if self.is_billing_page() => {
                // Billing's page spots are the plan's buttons.
                self.shell.profile.focus = ScreenFocus::Page;
                self.press_billing(index);
            }
            Some(ShellHover::Row(index)) => self.work_shell_row(index, Step::Next),
            Some(ShellHover::Dock(app)) => self.switch_shell_app(app),
            None => {}
        }
    }

    /// The wheel over the left panel's column picks the next or previous
    /// area; over Dev's feed it moves the pick, and over Billing's page
    /// it scrolls the page.
    fn wheel_shell(&mut self, column: u16, down: bool) {
        let over_list = self
            .shell
            .areas
            .list
            .first()
            .is_some_and(|&(rect, _)| column >= rect.x && column < rect.right());
        if !over_list {
            if self.shell.app == ShellApp::Dev {
                self.wheel_feed(down);
            } else if self.is_billing_page() {
                self.scroll_billing(if down { 3 } else { -3 });
            }
            return;
        }
        let area = self.shell_screen().map_or(0, |screen| screen.area);
        let last = self.shell_area_names().len().saturating_sub(1);
        let next = if down {
            (area + 1).min(last)
        } else {
            area.saturating_sub(1)
        };
        self.pick_shell_area(next);
    }
}
