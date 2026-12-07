//! Keys of Profile › Billing: `r` loads it again from the list or the
//! page; moving into the page gives it the keys and picks the plan's
//! first button. There the arrows Up and Down, Page Up and Down, Home and
//! End scroll it; Left and Right (or `h` and `l`) move the pick among the
//! plan's buttons; Enter or Space press it; Esc, Tab or `q` go back to
//! the list. While Cancel plan asks to confirm, `y` cancels and `n` or
//! Esc keep the plan.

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
            self.clear_finished_billing_action();
            self.load_billing();
            return true;
        }
        match focus {
            ScreenFocus::List => self.billing_list_key(key),
            ScreenFocus::Page => {
                if !(self.is_confirming_cancel() && self.billing_confirm_key(key)) {
                    self.billing_page_key(key);
                }
                true
            }
        }
    }

    fn billing_list_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Enter | KeyCode::Right | KeyCode::Tab | KeyCode::Char('l') => {
                self.shell.profile.focus = ScreenFocus::Page;
                self.shell.billing.actions.picked = 0;
                self.request_redraw();
                true
            }
            _ => false,
        }
    }

    /// A key answering whether to cancel. Returns whether it was one.
    fn billing_confirm_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Char('y' | 'Y') => {
                // Cancel plan is the question's second button.
                self.press_billing(1);
                true
            }
            KeyCode::Char('n' | 'N') | KeyCode::Esc => {
                self.keep_billing_plan();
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
            KeyCode::Left | KeyCode::Char('h') => self.move_billing_pick(-1),
            KeyCode::Right | KeyCode::Char('l') => self.move_billing_pick(1),
            KeyCode::Enter | KeyCode::Char(' ') => {
                let last = self.billing_targets().len().saturating_sub(1);
                self.press_billing(self.shell.billing.actions.picked.min(last));
            }
            KeyCode::Esc | KeyCode::Tab | KeyCode::BackTab | KeyCode::Char('q') => {
                if self.is_confirming_cancel() {
                    self.keep_billing_plan();
                }
                self.shell.profile.focus = ScreenFocus::List;
                self.request_redraw();
            }
            _ => {}
        }
    }
}
