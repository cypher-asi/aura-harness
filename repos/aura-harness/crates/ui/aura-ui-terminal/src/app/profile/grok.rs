//! Grok's optional code lives only on Profile > Plans, never in a chat draft.
use super::super::paste_routes::is_paste_key;
use super::super::shell::ScreenFocus;
use super::{App, PageRow, RowAction, ShellApp, Value};
use crate::events::UiEvent;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

const CODE_ROW: usize = 4;

#[derive(Default)]
pub(crate) enum SignIn {
    #[default]
    Idle,
    Waiting(String),
    Verifying,
    Linked,
    Failed(String),
}

impl std::fmt::Debug for SignIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Grok sign-in (private)")
    }
}

impl SignIn {
    pub(crate) fn active(&self) -> bool {
        matches!(self, Self::Waiting(_) | Self::Verifying)
    }

    pub(crate) fn rows(&self) -> Vec<PageRow> {
        let mut rows = vec![PageRow::heading("Grok sign-in")];
        match self {
            Self::Idle => return Vec::new(),
            Self::Waiting(code) => {
                rows.push(PageRow::info("Waiting", "Finish sign-in in your browser."));
                rows.push(PageRow::info(
                    "If asked",
                    "Paste the code below and press Enter.",
                ));
                rows.push(PageRow::gap());
                let masked = if code.is_empty() {
                    "[ Paste Grok code here ]".to_string()
                } else {
                    format!("[ {} ]", "•".repeat(code.chars().count().min(24)))
                };
                rows.push(PageRow::control("Grok code", masked, RowAction::GrokCode));
                rows.push(PageRow::control("Connect", "Enter", RowAction::SubmitGrok));
                rows.push(PageRow::control("Cancel", "Esc", RowAction::CancelGrok));
                rows.push(PageRow::gap());
                rows.push(PageRow::info(
                    "Access",
                    "Grok Build sign-in and API access.",
                ));
                rows.push(PageRow::info(
                    "Note",
                    "xAI does not list Aura as a supported client.",
                ));
            }
            Self::Verifying => rows.push(PageRow::info("Grok", "Checking sign-in…")),
            Self::Linked => {
                rows.push(
                    PageRow::info("Linked", "No further code needed. Close the browser tab.")
                        .tone(Value::Flag),
                );
            }
            Self::Failed(message) => {
                rows.push(PageRow::info("Sign-in failed", message).tone(Value::Error))
            }
        }
        rows.push(PageRow::gap());
        rows
    }
}

impl App {
    pub(in crate::app) fn leave_grok_sign_in(&mut self) {
        if matches!(self.pending.grok, SignIn::Waiting(_)) {
            self.send_grok_code(true);
        } else if !self.pending.grok.active() {
            self.pending.grok = SignIn::Idle;
        }
    }

    pub(in crate::app) fn on_plans_page(&self) -> bool {
        self.shell.app == ShellApp::Profile && self.shell.profile.area == 1
    }

    pub(in crate::app) fn begin_grok_sign_in(&mut self) {
        self.switch_shell_app(ShellApp::Profile);
        self.pick_shell_area(1);
        self.shell.profile.focus = ScreenFocus::Page;
        self.shell.profile.row = CODE_ROW;
        self.pending.grok = SignIn::Waiting(String::new());
        self.request_redraw();
    }

    pub(in crate::app) fn finish_grok_sign_in(&mut self, result: Result<(), String>) {
        if self.pending.grok.active() {
            self.pending.grok = match result {
                Ok(()) => SignIn::Linked,
                Err(reason) => SignIn::Failed(reason),
            };
            self.shell.profile.row = 0;
            self.shell.profile.focus = ScreenFocus::List;
            self.request_redraw();
        }
    }

    // Swallow late pastes on Plans even when the redirect already won.
    pub(in crate::app) fn paste_grok_code(&mut self, text: &str) -> bool {
        if !self.on_plans_page() {
            return false;
        }
        if let SignIn::Waiting(code) = &mut self.pending.grok {
            let text = text.trim();
            if text.len() <= 8192 && !text.contains(char::is_whitespace) {
                *code = text.into();
                self.shell.profile.row = CODE_ROW;
                self.shell.profile.focus = ScreenFocus::Page;
                self.request_redraw();
            }
        }
        true
    }

    pub(in crate::app) fn send_grok_code(&mut self, cancel: bool) {
        let SignIn::Waiting(code) = &mut self.pending.grok else {
            return;
        };
        if !cancel && code.is_empty() {
            self.shell.profile.row = CODE_ROW;
            return;
        }
        let Some(tx) = &self.link.event_tx else {
            return;
        };
        let Ok(slot) = tx.try_reserve() else { return };
        let value = if cancel {
            String::new()
        } else {
            std::mem::take(code)
        };
        slot.send(UiEvent::LinkCode(value));
        self.pending.grok = if cancel {
            SignIn::Idle
        } else {
            SignIn::Verifying
        };
        if cancel {
            self.pending.model = None;
        }
        self.shell.profile.row = 0;
        self.shell.profile.focus = ScreenFocus::List;
        self.request_redraw();
    }

    pub(in crate::app) fn grok_sign_in_key(&mut self, key: KeyEvent) -> bool {
        if !self.on_plans_page() || !self.pending.grok.active() {
            return false;
        }
        if key.code == KeyCode::Esc {
            self.send_grok_code(true);
            return true;
        }
        if !matches!(self.pending.grok, SignIn::Waiting(_)) {
            return true;
        }
        if is_paste_key(key) {
            self.request_paste();
            return true;
        }
        if self.shell.profile.focus != ScreenFocus::Page || self.shell.profile.row != CODE_ROW {
            return false;
        }
        let SignIn::Waiting(code) = &mut self.pending.grok else {
            return false;
        };
        match key.code {
            KeyCode::Enter => self.send_grok_code(false),
            KeyCode::Backspace => {
                code.pop();
            }
            KeyCode::Delete => code.clear(),
            KeyCode::Char(c)
                if !key.modifiers.intersects(
                    KeyModifiers::CONTROL | KeyModifiers::SUPER | KeyModifiers::ALT,
                ) =>
            {
                if c.is_ascii_graphic() && code.len() < 8192 {
                    code.push(c);
                }
            }
            _ => return false,
        }
        self.request_redraw();
        true
    }
}
