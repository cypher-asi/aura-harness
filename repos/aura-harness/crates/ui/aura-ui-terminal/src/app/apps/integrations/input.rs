//! The Integrations app's asks on the input line: a key, a login's
//! username then its password, a setting's value, or something for the
//! VAULT screen, as an integration's menu starts them. A key or password
//! is masked in the input and goes only into the event sent.

use crate::app::apps::vault::VaultAsk;
use crate::app::{App, AppState};
use crate::events::{IntegrationAction, IntegrationView};
use crate::terminal::KeyResult;
use crossterm::event::{KeyCode, KeyEvent};

/// What the input is asking for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Asking {
    /// A key for integration `id`
    Key { id: String, prompt: String },
    /// The username of integration `id`'s login, then its password
    LoginUsername {
        id: String,
        prompt: String,
        password_prompt: String,
    },
    /// The password of integration `id`'s login, after `username`
    LoginPassword {
        id: String,
        username: String,
        prompt: String,
    },
    /// A value for setting `key` of `id`
    Setting {
        id: String,
        key: String,
        prompt: String,
    },
    /// Something for the VAULT screen ([`super::super::vault`])
    Vault { ask: VaultAsk, prompt: String },
}

impl App {
    pub(super) fn ask_integration_key(&mut self, row: &IntegrationView) {
        if let Some(labels) = &row.takes_login {
            self.ask_integration(Asking::LoginUsername {
                id: row.id.clone(),
                prompt: format!("{} {}: ", row.name, labels.username),
                password_prompt: format!("{} {}: ", row.name, labels.password),
            });
            return;
        }
        let Some(label) = &row.takes_key else {
            self.notify_integration(match &row.login {
                Some(login) => format!("Run {login} in a terminal, then Test"),
                None => format!("{} needs no sign-in", row.name),
            });
            return;
        };
        let prompt = format!("{} {label}: ", row.name);
        self.ask_integration(Asking::Key {
            id: row.id.clone(),
            prompt,
        });
    }

    /// Ask for setting `key` of integration `id` in the input.
    pub(in crate::app) fn ask_integration_setting(&mut self, id: &str, key: &str) {
        let Some(row) = self.integrations.rows.iter().find(|row| row.id == id) else {
            return;
        };
        let Some(field) = row.config.iter().find(|field| field.key == key) else {
            return;
        };
        let prompt = format!("{} {}: ", row.name, field.label);
        self.ask_integration(Asking::Setting {
            id: id.to_string(),
            key: key.to_string(),
            prompt,
        });
    }

    /// Ask `ask` of the VAULT screen in the input.
    pub(in crate::app) fn ask_integration_vault(&mut self, ask: VaultAsk) {
        let prompt = ask.prompt();
        self.ask_integration(Asking::Vault { ask, prompt });
    }

    fn ask_integration(&mut self, asking: Asking) {
        // The input line is below the chat, which the page covers.
        if self.integration_draws_center() {
            self.close_integration_page();
        }
        self.integrations.asking = Some(asking);
        self.input.text.clear();
        self.input.cursor_pos = 0;
        self.chat_state = AppState::IntegrationInput;
    }

    /// A key while the input asks for a key or setting: Enter sends it,
    /// Esc gives up.
    pub(in crate::app) fn handle_integration_input_key(&mut self, key: KeyEvent) -> KeyResult {
        match key.code {
            KeyCode::Esc => {
                self.end_integration_input();
            }
            KeyCode::Enter => self.submit_integration_input(),
            _ => {
                self.edit_input(key);
            }
        }
        KeyResult::continue_running()
    }

    fn end_integration_input(&mut self) -> Option<Asking> {
        self.input.text.clear();
        self.input.cursor_pos = 0;
        self.chat_state = AppState::Idle;
        self.integrations.asking.take()
    }

    fn submit_integration_input(&mut self) {
        let value = std::mem::take(&mut self.input.text);
        match self.end_integration_input() {
            Some(Asking::Key { id, .. }) if !value.trim().is_empty() => {
                self.mark_integration_busy(&id);
                self.act_on_integration(&id, IntegrationAction::Connect { secret: value });
            }
            Some(Asking::LoginUsername {
                id,
                password_prompt,
                ..
            }) if !value.trim().is_empty() => {
                self.ask_integration(Asking::LoginPassword {
                    id,
                    username: value.trim().to_string(),
                    prompt: password_prompt,
                });
            }
            Some(Asking::LoginPassword { id, username, .. }) if !value.is_empty() => {
                self.mark_integration_busy(&id);
                let password = value;
                self.act_on_integration(
                    &id,
                    IntegrationAction::ConnectLogin { username, password },
                );
            }
            Some(Asking::Setting { id, key, .. }) => {
                let value = value.trim().to_string();
                self.act_on_integration(&id, IntegrationAction::Configure { key, value });
            }
            Some(Asking::Vault { ask, .. }) => self.submit_vault_input(ask, value),
            _ => {}
        }
    }

    /// The input's prompt while it asks for a key or setting.
    #[must_use]
    pub fn integration_prompt(&self) -> &str {
        match &self.integrations.asking {
            Some(
                Asking::Key { prompt, .. }
                | Asking::LoginUsername { prompt, .. }
                | Asking::LoginPassword { prompt, .. }
                | Asking::Setting { prompt, .. }
                | Asking::Vault { prompt, .. },
            ) => prompt,
            None => "",
        }
    }

    /// Whether the input holds a key, drawn masked.
    #[must_use]
    pub const fn integration_input_is_secret(&self) -> bool {
        match &self.integrations.asking {
            Some(Asking::Key { .. } | Asking::LoginPassword { .. }) => true,
            Some(Asking::Vault { ask, .. }) => ask.is_secret(),
            _ => false,
        }
    }
}
