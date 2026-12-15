//! Keys, the wheel and clicks of Dev › Features.

use super::App;
use crate::app::shell::ScreenFocus;
use crossterm::event::{KeyCode, KeyEvent};

/// Entries Page Up and Page Down move the pick by.
const PAGE_STEP: usize = 5;

impl App {
    /// A key in Dev's list of areas that is Dev's own: `r` reads the feed
    /// again, and moving into the page goes into the feed. Returns
    /// whether it was.
    pub(in crate::app) fn dev_list_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Char('r') => self.reload_release_feed(),
            KeyCode::Enter | KeyCode::Right | KeyCode::Tab | KeyCode::Char('l') => {
                let row = self.shell.dev.row;
                self.pick_feed_entry(row);
            }
            _ => return false,
        }
        true
    }

    /// A key while the feed has the keys.
    pub(in crate::app) fn dev_page_key(&mut self, key: KeyEvent) {
        let row = self.shell.dev.row;
        let last = self.feed_len().saturating_sub(1);
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.pick_feed_entry(row.saturating_sub(1)),
            KeyCode::Down | KeyCode::Char('j') => self.pick_feed_entry(row + 1),
            KeyCode::PageUp => self.pick_feed_entry(row.saturating_sub(PAGE_STEP)),
            KeyCode::PageDown => self.pick_feed_entry(row + PAGE_STEP),
            KeyCode::Home => self.pick_feed_entry(0),
            KeyCode::End => self.pick_feed_entry(last),
            KeyCode::Enter | KeyCode::Char('c') => self.copy_feed_commit(),
            KeyCode::Char('r') => self.reload_release_feed(),
            KeyCode::Esc | KeyCode::Tab | KeyCode::BackTab | KeyCode::Char('q') => {
                self.shell.dev.focus = ScreenFocus::List;
                self.request_redraw();
            }
            _ => {}
        }
    }

    /// The wheel over the feed moves the pick down or up.
    pub(in crate::app) fn wheel_feed(&mut self, down: bool) {
        let next = match self.feed_picked() {
            None => 0,
            Some(row) if down => row + 1,
            Some(row) => row.saturating_sub(1),
        };
        self.pick_feed_entry(next);
    }
}
