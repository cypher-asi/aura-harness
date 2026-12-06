//! The Integrations app: every integration (`docs/integrations.md`), a
//! row each with its status dot and name.
//!
//! A left click on a row shows its page in the main panel, where its
//! settings, key or login are edited in place and saved ([`page`]).
//!
//! A right click on a row opens its menu there (see `context_menu`):
//! "Connect" asks for a key, "Settings" lists the settings in a submenu
//! and asks for the one picked, both on the input line ([`input`]),
//! "Test" runs the health check and "Disconnect" removes the stored key.
//! What an action said shows as a notice once the session sends the list
//! back with it.
//!
//! The list comes from the session (`UiCommand::SetIntegrations`), asked
//! for each time the tab is shown. Actions go back as
//! `UiEvent::Integration`. A key typed is masked and goes only into that
//! event, whose `Debug` hides it.

mod input;
pub(crate) mod page;

pub(crate) use page::form::IntegrationForm;

use super::super::{contains, App, NotificationType};
use super::vault::VaultState;
use crate::app::context_menu::MenuItem;
use crate::app::list_search::{shown_indices, shown_position, SearchList};
use crate::app::wheel_views::WheelList;
use crate::events::{
    IntegrationAction, IntegrationFieldView, IntegrationNote, IntegrationState, IntegrationView,
    UiEvent,
};
use input::Asking;
use page::IntegrationPage;
use ratatui::layout::{Position, Rect};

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
    /// The integration whose page the main panel shows, while one does
    page: Option<IntegrationPage>,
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

    /// What the list says with no integration in it: that it is still
    /// loading, or that there are none.
    pub(crate) const fn integrations_empty_text(&self) -> &'static str {
        if self.integrations.loaded {
            super::empty::NO_INTEGRATIONS
        } else {
            super::empty::INTEGRATIONS_LOADING
        }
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
        self.refresh_integration_page(seen);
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

    /// A click or a right click (`menu`) on the list: the page of the row
    /// under the pointer for a click, its menu there for a right click.
    /// Returns whether a page or a menu opened. The pinned "Vault ›"
    /// opens the vault; while it is open, the click is the vault's.
    pub(super) fn open_integration_menu_at(&mut self, column: u16, row: u16, menu: bool) -> bool {
        if self.vault_open() {
            return self.click_vault(column, row, menu);
        }
        match self.integration_row_at(column, row) {
            Some(index) if index == self.integrations.rows.len() => {
                self.open_vault();
                true
            }
            Some(index) if menu => self.open_integration_menu(index, Position::new(column, row)),
            Some(index) => {
                self.open_integration_page(index);
                true
            }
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
