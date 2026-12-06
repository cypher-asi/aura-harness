//! Keys of Profile › Billing, which has no rows to pick: `r` loads it
//! again from the list or the page; moving into the page gives it the
//! keys, where the arrows, Page Up and Down, Home and End scroll it and
//! Esc, Tab or `q` go back to the list.

use super::App;
use crate::app::shell::ScreenFocus;
use crossterm::event::{KeyCode, KeyEvent};

/// Rows Page Up and Page Down scroll by.
const PAGE_ROWS: i32 = 10;

impl App {
    /// A key while Billing is in front that is Billing's own. Returns
    /// whether it was.
    pub(in crate::app) fn billing_key(&mut self, key: KeyEvent, focus: ScreenFocus) -> bool {
        if key.code == KeyCode::Char('r') {
            self.load_billing();
            return true;
        }
        match focus {
            ScreenFocus::List => self.billing_list_key(key),
            ScreenFocus::Page => {
                self.billing_page_key(key);
                true
            }
        }
    }

    fn billing_list_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Enter | KeyCode::Right | KeyCode::Tab | KeyCode::Char('l') => {
                self.shell.profile.focus = ScreenFocus::Page;
                self.request_redraw();
                true
            }
            _ => false,
        }
    }

    fn billing_page_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.scroll_billing(-1),
            KeyCode::Down | KeyCode::Char('j') => self.scroll_billing(1),
            KeyCode::PageUp => self.scroll_billing(-PAGE_ROWS),
            KeyCode::PageDown => self.scroll_billing(PAGE_ROWS),
            KeyCode::Home => self.scroll_billing(i32::MIN),
            KeyCode::End => self.scroll_billing(i32::MAX),
            KeyCode::Esc | KeyCode::Tab | KeyCode::BackTab | KeyCode::Char('q') => {
                self.shell.profile.focus = ScreenFocus::List;
                self.request_redraw();
            }
            _ => {}
        }
    }
}
