//! Keys of the shell: Alt+Shift+H, P, D and S bring an app to the front
//! wherever the keys are, and while Profile, Dev or Settings is in front
//! every key is theirs. Dev's feed has keys of its own (`app::dev`).
//!
//! - In the list of areas: Up and Down (or `k` and `j`) pick an area,
//!   Enter, Right or Tab move into its page, Esc or `q` go back to Home.
//! - In the page: Up and Down pick a row, Enter or Space work it, Right
//!   and Left step a choice forward and back, Esc or Tab go back to the
//!   list.

use super::{App, ScreenFocus, ShellApp, Step};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// The app Alt+Shift+`key` brings to the front. A terminal reports the
/// shifted letter (`S` with Alt); the desktop reports the plain one with
/// Shift held. Alt with a lowercase letter alone is left to the chat's
/// own shortcuts (Alt+H, Alt+T).
fn app_shortcut(key: KeyEvent) -> Option<ShellApp> {
    if !key.modifiers.contains(KeyModifiers::ALT)
        || key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER)
    {
        return None;
    }
    let KeyCode::Char(c) = key.code else {
        return None;
    };
    let shifted = c.is_ascii_uppercase() || key.modifiers.contains(KeyModifiers::SHIFT);
    if !shifted {
        return None;
    }
    ShellApp::ALL
        .into_iter()
        .find(|app| app.key() == c.to_ascii_lowercase())
}

impl App {
    /// Handle `key` when it is the shell's: an app shortcut, or any key
    /// while Profile, Dev or Settings is in front. Returns whether it was.
    pub(in crate::app) fn shell_key(&mut self, key: KeyEvent) -> bool {
        if let Some(app) = app_shortcut(key) {
            self.switch_shell_app(app);
            return true;
        }
        if self.shell.app == ShellApp::Notes {
            self.notes_key(key);
            return true;
        }
        let Some(focus) = self.shell_screen().map(|screen| screen.focus) else {
            return false;
        };
        if self.is_billing_page() && self.billing_key(key, focus) {
            return true;
        }
        let dev = self.shell.app == ShellApp::Dev;
        match focus {
            ScreenFocus::List if dev && self.dev_list_key(key) => {}
            ScreenFocus::List => self.shell_list_key(key),
            ScreenFocus::Page if dev => self.dev_page_key(key),
            ScreenFocus::Page => self.shell_page_key(key),
        }
        true
    }

    fn shell_list_key(&mut self, key: KeyEvent) {
        let area = self.shell_screen().map_or(0, |screen| screen.area);
        let last = self.shell_area_names().len().saturating_sub(1);
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.pick_shell_area(area.saturating_sub(1)),
            KeyCode::Down | KeyCode::Char('j') => self.pick_shell_area((area + 1).min(last)),
            KeyCode::Home => self.pick_shell_area(0),
            KeyCode::End => self.pick_shell_area(last),
            KeyCode::Enter | KeyCode::Right | KeyCode::Tab | KeyCode::Char('l') => {
                self.enter_shell_page();
            }
            KeyCode::Esc | KeyCode::Char('q') => self.switch_shell_app(ShellApp::Home),
            _ => {}
        }
    }

    fn shell_page_key(&mut self, key: KeyEvent) {
        let row = self.shell_screen().map_or(0, |screen| screen.row);
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.move_shell_row(false),
            KeyCode::Down | KeyCode::Char('j') => self.move_shell_row(true),
            KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Right | KeyCode::Char('l') => {
                self.work_shell_row(row, Step::Next);
            }
            KeyCode::Left | KeyCode::Char('h') => self.work_shell_row(row, Step::Back),
            KeyCode::Esc | KeyCode::Tab | KeyCode::BackTab | KeyCode::Char('q') => {
                self.account.pending_unlink = None;
                self.set_shell_focus(ScreenFocus::List);
            }
            _ => {}
        }
    }

    /// Move into the page of the area picked, on the row it was left on,
    /// or its first row that can be picked; a page with none keeps the
    /// list.
    fn enter_shell_page(&mut self) {
        let rows = self.pickable_rows();
        let Some(&first) = rows.first() else {
            return;
        };
        if let Some(screen) = self.shell_screen_mut() {
            screen.focus = ScreenFocus::Page;
            if !rows.contains(&screen.row) {
                screen.row = first;
            }
        }
        self.request_redraw();
    }

    /// Pick the next row that can be picked, or the one before it.
    fn move_shell_row(&mut self, down: bool) {
        let rows = self.pickable_rows();
        let Some(screen) = self.shell_screen_mut() else {
            return;
        };
        let at = screen.row;
        let next = if down {
            rows.iter().copied().find(|&row| row > at)
        } else {
            rows.iter().copied().rev().find(|&row| row < at)
        };
        if let Some(next) = next {
            screen.row = next;
        }
        self.request_redraw();
    }

    fn set_shell_focus(&mut self, focus: ScreenFocus) {
        if let Some(screen) = self.shell_screen_mut() {
            screen.focus = focus;
        }
        self.request_redraw();
    }
}
