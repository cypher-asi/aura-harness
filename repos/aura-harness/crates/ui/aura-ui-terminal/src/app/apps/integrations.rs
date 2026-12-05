//! The Integrations app: every integration (`docs/integrations.md`), a
//! row each with its status dot and name.
//!
//! What can be done with one is in its menu (see `context_menu`), which
//! a click or a right click on its row opens there: "Connect…" asks for
//! a key, "Settings" lists the
//! settings in a submenu and asks for the one picked, "Test" runs the
//! health check and "Disconnect" removes the stored key. What an action
//! said shows as a notice once the session sends the list back with it.
//!
//! The list comes from the session (`UiCommand::SetIntegrations`), asked
//! for each time the tab is shown. Actions go back as
//! `UiEvent::Integration`. A key typed for Connect is masked in the input
//! and goes only into that event, whose `Debug` hides it.

use super::super::{contains, App, AppState, NotificationType};
use super::vault::{VaultAsk, VaultState};
use crate::app::context_menu::MenuItem;
use crate::app::list_search::{shown_indices, shown_position, SearchList};
use crate::app::wheel_views::WheelList;
use crate::events::{
    IntegrationAction, IntegrationFieldView, IntegrationNote, IntegrationState, IntegrationView,
    UiEvent,
};
use crate::terminal::KeyResult;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Position, Rect};

/// What the input is asking for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Asking {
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
    /// Something for the VAULT screen ([`super::vault`])
    Vault { ask: VaultAsk, prompt: String },
    /// The target branch of project `project_id`; empty clears it
    ProjectTarget { project_id: String, prompt: String },
}

/// The Integrations app's state.
#[derive(Debug, Default)]
pub(crate) struct IntegrationsState {
    rows: Vec<IntegrationView>,
    selected: usize,
    loaded: bool,
    asking: Option<Asking>,
    /// The integrations an action was sent for, once per action, until a
    /// list brings what it said
    acted: Vec<String>,
    /// The newest note any list brought, by its `seq`
    seen: u64,
    /// The first row shown; the wheel moves it ([`WheelList::Integrations`])
    pub(in crate::app) scroll: usize,
    /// The VAULT screen, shown in this app's place while open
    pub(in crate::app) vault: VaultState,
}

impl App {
    /// The integrations listed, in order.
    #[must_use]
    pub fn integrations(&self) -> &[IntegrationView] {
        &self.integrations.rows
    }

    /// Whether the list has come from the session.
    #[must_use]
    pub const fn integrations_loaded(&self) -> bool {
        self.integrations.loaded
    }

    /// The highlighted row.
    #[must_use]
    pub const fn selected_integration(&self) -> usize {
        self.integrations.selected
    }

    /// The settings integration `id` shows, in order.
    pub(crate) fn integration_settings(&self, id: &str) -> &[IntegrationFieldView] {
        self.integrations
            .rows
            .iter()
            .find(|row| row.id == id)
            .map_or(&[], |row| row.config.as_slice())
    }

    /// Take a new list. A note it brings that is newer than any before,
    /// on an integration this UI sent an action for, is what that action
    /// said: it shows as a notice.
    pub(in crate::app) fn set_integrations(&mut self, rows: Vec<IntegrationView>) {
        let seen = self.integrations.seen;
        for row in &rows {
            let Some(note) = row.note.as_ref().filter(|note| note.seq > seen) else {
                continue;
            };
            self.integrations.seen = self.integrations.seen.max(note.seq);
            if let Some(at) = self.integrations.acted.iter().position(|id| *id == row.id) {
                self.integrations.acted.remove(at);
                self.announce_integration_note(row, note);
            }
        }
        self.integrations.selected = self.integrations.selected.min(rows.len().saturating_sub(1));
        self.integrations.rows = rows;
        self.integrations.loaded = true;
    }

    /// Say what an action on `row` said, as a success or an error.
    fn announce_integration_note(&mut self, row: &IntegrationView, note: &IntegrationNote) {
        // Most errors name the integration already.
        let named = note.text.starts_with(&row.id) || note.text.starts_with(&row.name);
        let text = if named {
            note.text.clone()
        } else {
            format!("{}: {}", row.name, note.text)
        };
        let kind = if note.ok {
            NotificationType::Success
        } else {
            NotificationType::Error
        };
        self.notifications.show(Some((text, kind)));
    }

    /// Record where the list's rows were drawn this frame.
    pub(crate) fn set_integration_rows_area(&mut self, area: Rect) {
        self.areas.integration_rows = Some(area);
    }

    /// The integrations the list shows, by index: those whose name holds
    /// its search, all of them without one.
    #[must_use]
    pub(crate) fn shown_integrations(&self) -> Vec<usize> {
        let needle = self.search_needle(SearchList::Integrations);
        shown_indices(&self.integrations.rows, needle.as_deref(), |row| &row.name)
    }

    /// The first row to show in a list `visible` rows tall: where the
    /// wheel left it while the highlight stays, else moved as little as
    /// needed to show the highlight, among the integrations shown.
    pub(crate) fn sync_integrations_scroll(&mut self, visible: usize) -> usize {
        let shown = self.shown_integrations();
        let list = &self.integrations;
        let at = shown_position(&shown, list.selected, list.rows.len());
        let first = self.panels.wheel.place(
            WheelList::Integrations,
            (list.scroll, at),
            (visible, shown.len()),
        );
        self.integrations.scroll = first;
        first
    }

    /// The row drawn at a screen cell: an integration's, the pinned
    /// "Vault ›" as the list's length, or, while the vault is open, its
    /// row ([`App::vault_row_at`]).
    pub(in crate::app) fn integration_row_at(&self, column: u16, row: u16) -> Option<usize> {
        if self.vault_open() {
            return self.vault_row_at(column, row);
        }
        if self.on_vault_entry(column, row) {
            return Some(self.integrations.rows.len());
        }
        let rows = self
            .areas
            .integration_rows
            .filter(|&rows| contains(Some(rows), column, row))?;
        let at = self.integrations.scroll + usize::from(row - rows.y);
        self.shown_integrations().get(at).copied()
    }

    /// The tab came to the front: ask for the list again.
    pub(super) fn show_integrations_app(&mut self) {
        self.send_integration("", IntegrationAction::Refresh);
        if self.vault_open() {
            self.open_vault();
        }
    }

    /// Highlight row `index`, kept inside the list.
    pub(in crate::app) fn select_integration(&mut self, index: usize) {
        self.integrations.selected = index.min(self.integrations.rows.len().saturating_sub(1));
    }

    /// A click or a right click (`menu`) on the list: the menu of the row
    /// under the pointer, there. Returns whether a menu opened.
    /// The pinned "Vault ›" opens the vault; while it is open, the click
    /// is the vault's.
    pub(super) fn open_integration_menu_at(&mut self, column: u16, row: u16, menu: bool) -> bool {
        if self.vault_open() {
            return self.click_vault(column, row, menu);
        }
        match self.integration_row_at(column, row) {
            Some(index) if index == self.integrations.rows.len() => {
                self.open_vault();
                true
            }
            Some(index) => self.open_integration_menu(index, Position::new(column, row)),
            None => false,
        }
    }

    /// Run `item` of integration `id`'s menu.
    pub(in crate::app) fn run_integration_item(&mut self, item: MenuItem, id: &str) {
        let Some(row) = self
            .integrations
            .rows
            .iter()
            .find(|row| row.id == id)
            .cloned()
        else {
            return;
        };
        match item {
            MenuItem::Connect => self.ask_integration_key(&row),
            MenuItem::Test => {
                self.mark_integration_busy(id);
                self.act_on_integration(id, IntegrationAction::Test);
            }
            MenuItem::Disconnect if row.stored => {
                self.act_on_integration(id, IntegrationAction::Disconnect);
            }
            MenuItem::Disconnect => self.notify_integration(match &row.login {
                Some(login) => format!(
                    "{} has no stored key; sign out where you ran {login}",
                    row.name
                ),
                None => format!("{} has no stored key to remove", row.name),
            }),
            // Settings opens its submenu instead of running; nothing else
            // is in an integration's menu.
            _ => {}
        }
    }

    fn ask_integration_key(&mut self, row: &IntegrationView) {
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

    /// Ask on the input line for the target branch of the project with
    /// id `project_id`, its setting filled in. Enter sends it; an empty
    /// line clears the setting, so the branch is detected again.
    pub(in crate::app) fn ask_project_target(&mut self, project_id: &str) {
        let Some(project) = self.projects().iter().find(|p| p.id == project_id) else {
            return;
        };
        let prompt = format!("Target branch of {} (empty detects it): ", project.name);
        let setting = project.target.as_ref().and_then(|t| t.setting.clone());
        self.ask_integration(Asking::ProjectTarget {
            project_id: project_id.to_string(),
            prompt,
        });
        let setting = setting.unwrap_or_default();
        self.input.cursor_pos = setting.len();
        self.input.text = setting;
    }

    /// Ask `ask` of the VAULT screen in the input.
    pub(in crate::app) fn ask_integration_vault(&mut self, ask: VaultAsk) {
        let prompt = ask.prompt();
        self.ask_integration(Asking::Vault { ask, prompt });
    }

    fn ask_integration(&mut self, asking: Asking) {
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
            Some(Asking::ProjectTarget { project_id, .. }) => {
                let branch = Some(value.trim().to_string()).filter(|branch| !branch.is_empty());
                let edit = crate::events::ProjectTargetEdit { project_id, branch };
                self.try_send_event(UiEvent::SetProjectTarget(edit));
            }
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
                | Asking::Vault { prompt, .. }
                | Asking::ProjectTarget { prompt, .. },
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

    fn mark_integration_busy(&mut self, id: &str) {
        if let Some(row) = self.integrations.rows.iter_mut().find(|row| row.id == id) {
            row.state = IntegrationState::Busy;
        }
    }

    fn notify_integration(&mut self, text: String) {
        self.notifications
            .show(Some((text, NotificationType::Warning)));
    }

    /// Send `action` for integration `id`; what it said shows once the
    /// list comes back with it.
    fn act_on_integration(&mut self, id: &str, action: IntegrationAction) {
        self.integrations.acted.push(id.to_string());
        self.send_integration(id, action);
    }

    fn send_integration(&mut self, id: &str, action: IntegrationAction) {
        self.try_send_event(UiEvent::Integration {
            id: id.to_string(),
            action,
        });
    }
}
