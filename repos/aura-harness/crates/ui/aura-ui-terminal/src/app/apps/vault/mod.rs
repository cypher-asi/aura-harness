//! The VAULT screen (`docs/render-network-and-vault.md`, phase V4): a
//! mode of the Integrations app, so it moves with that app wherever the
//! app shell puts it. "Vault ›", pinned under the integrations, opens it.
//!
//! - **The list** has a row per entry: its state's dot and its name,
//!   then what it is, who may use it, how it reaches cloud machines and
//!   its fingerprint, muted. The search row's "+" opens
//!   the vault's menu: Add, Audit, Rekey vault… and back to the
//!   integrations.
//! - **An entry's menu** ([`menu`]) rotates it, sets its integrations,
//!   access and cloud delivery, shows its audit, copies its value after
//!   the name is typed, or deletes it.
//! - **The audit** replaces the list until "‹ Vault", pinned, is clicked.
//!
//! The screen comes from the session (`UiCommand::SetVault`), asked for
//! each time it is shown; actions go back as `UiEvent::Vault`. **No value
//! is ever drawn:** one typed in is masked in the input and goes only into
//! the event, and one copied out (`UiCommand::CopySecret`) goes straight
//! to the clipboard after the next frame.

mod input;
mod menu;

pub(crate) use input::VaultAsk;
pub(crate) use menu::VaultPick;

use super::super::{contains, App, NotificationType};
use crate::app::list_search::{shown_indices, shown_position, SearchList};
use crate::events::{
    RevealedSecret, UiEvent, VaultAction, VaultAuditView, VaultEntryView, VaultView,
};
use ratatui::layout::{Position, Rect};

/// The VAULT screen's state, kept in the Integrations app's.
#[derive(Debug, Default)]
pub(crate) struct VaultState {
    /// Whether the Integrations app shows the vault
    open: bool,
    /// The screen as the session last sent it
    view: VaultView,
    /// Whether it came yet
    loaded: bool,
    /// The audit last sent, and whether it is shown instead of the list
    audit: Option<VaultAuditView>,
    showing_audit: bool,
    /// The highlighted entry
    selected: usize,
    /// The first row shown
    pub(in crate::app) scroll: usize,
    /// Whether an action was sent whose note hasn't come back
    acted: bool,
    /// The newest note seen, by its `seq`
    seen: u64,
    /// Where the rows, the pinned row and the integrations' "Vault ›"
    /// were drawn this frame
    rows_area: Option<Rect>,
    pinned_area: Option<Rect>,
    entry_area: Option<Rect>,
}

impl App {
    /// Whether the Integrations app shows the vault.
    #[must_use]
    pub fn vault_open(&self) -> bool {
        self.integrations.vault.open
    }

    /// Whether the vault shows its audit instead of its entries.
    #[must_use]
    pub fn vault_shows_audit(&self) -> bool {
        self.integrations.vault.open && self.integrations.vault.showing_audit
    }

    /// The vault's entries, as the session last sent them.
    #[must_use]
    pub fn vault_entries(&self) -> &[VaultEntryView] {
        &self.integrations.vault.view.entries
    }

    /// The audit shown, if any.
    #[must_use]
    pub fn vault_audit(&self) -> Option<&VaultAuditView> {
        self.integrations.vault.audit.as_ref()
    }

    /// Whether the screen came from the session, and whether its values
    /// outlive the session.
    #[must_use]
    pub const fn vault_loaded(&self) -> (bool, bool) {
        let vault = &self.integrations.vault;
        (vault.loaded, vault.view.persistent)
    }

    /// The highlighted entry.
    #[must_use]
    pub const fn selected_vault_entry(&self) -> usize {
        self.integrations.vault.selected
    }

    /// Show the vault in the Integrations app, asking for it again: what
    /// the pinned "Vault ›" does, for a host to call too.
    pub fn open_vault(&mut self) {
        let vault = &mut self.integrations.vault;
        vault.open = true;
        vault.showing_audit = false;
        vault.scroll = 0;
        self.send_vault(VaultAction::Refresh);
    }

    /// Back to the integrations.
    pub(in crate::app) fn close_vault(&mut self) {
        self.integrations.vault.open = false;
    }

    /// Take the screen. Its note, if newer than any before and this UI
    /// sent an action since, is what the action said: it shows as a
    /// notice. An audit it brings is shown.
    pub(in crate::app) fn set_vault(&mut self, view: VaultView) {
        let vault = &mut self.integrations.vault;
        let note = view.note.clone().filter(|note| note.seq > vault.seen);
        if let Some(note) = &note {
            vault.seen = note.seq;
        }
        if let Some(audit) = view.audit.clone() {
            vault.audit = Some(audit);
            vault.showing_audit = true;
            vault.scroll = 0;
        }
        vault.selected = vault.selected.min(view.entries.len().saturating_sub(1));
        vault.view = view;
        vault.loaded = true;
        if let Some(note) = note.filter(|_| std::mem::take(&mut vault.acted)) {
            let kind = if note.ok {
                NotificationType::Success
            } else {
                NotificationType::Error
            };
            self.notifications.show(Some((note.text, kind)));
        }
    }

    /// Put a value the session revealed on the clipboard after the next
    /// frame. It is never drawn.
    pub(in crate::app) fn copy_secret(&mut self, name: &str, value: &RevealedSecret) {
        self.select.copy_pending_text = Some(value.expose().to_string());
        self.select.copy_label = Some(format!("{name}'s value"));
        self.ticks.redraw = true;
    }

    /// Record where the list's rows and its pinned row were drawn.
    pub(crate) fn set_vault_areas(&mut self, rows: Rect, pinned: Rect) {
        self.integrations.vault.rows_area = Some(rows);
        self.integrations.vault.pinned_area = Some(pinned);
    }

    /// Record where the integrations' pinned "Vault ›" was drawn.
    pub(crate) fn set_vault_entry_area(&mut self, area: Rect) {
        self.integrations.vault.entry_area = Some(area);
    }

    /// The entries the vault lists, by index: those whose name holds its
    /// search, all of them without one.
    #[must_use]
    pub(crate) fn shown_vault_entries(&self) -> Vec<usize> {
        let needle = self.search_needle(SearchList::Vault);
        shown_indices(self.vault_entries(), needle.as_deref(), |entry| &entry.name)
    }

    /// How many rows the shown list scrolls through: the entries the
    /// search shows, or the audit's rows.
    fn vault_shown_len(&self) -> usize {
        if self.vault_shows_audit() {
            self.vault_len()
        } else {
            self.shown_vault_entries().len()
        }
    }

    /// How many rows the shown list has: entries, or audit rows. Its
    /// pinned row, or the search row's "+", is this index.
    fn vault_len(&self) -> usize {
        if self.vault_shows_audit() {
            self.vault_audit().map_or(0, |audit| audit.rows.len())
        } else {
            self.vault_entries().len()
        }
    }

    /// The first row to show in a list `visible` rows tall, moved as
    /// little as needed to show the highlighted entry.
    pub(crate) fn sync_vault_scroll(&mut self, visible: usize) -> usize {
        let len = self.vault_shown_len();
        let shown = self.shown_vault_entries();
        let entries = self.vault_entries().len();
        let vault = &mut self.integrations.vault;
        let visible = visible.max(1);
        if !vault.showing_audit {
            let at = shown_position(&shown, vault.selected, entries);
            if at < vault.scroll {
                vault.scroll = at;
            } else if at >= vault.scroll + visible {
                vault.scroll = at + 1 - visible;
            }
        }
        vault.scroll = vault.scroll.min(len.saturating_sub(visible));
        vault.scroll
    }

    /// Move the shown list by `delta` rows, as the wheel does.
    pub(in crate::app) fn scroll_vault(&mut self, delta: isize) {
        let len = self.vault_shown_len();
        let vault = &mut self.integrations.vault;
        vault.scroll = vault
            .scroll
            .saturating_add_signed(delta)
            .min(len.saturating_sub(1));
    }

    /// What is drawn at a screen cell while the vault is open: a row's
    /// index, or the shown list's length for the pinned row.
    pub(in crate::app) fn vault_row_at(&self, column: u16, row: u16) -> Option<usize> {
        let vault = &self.integrations.vault;
        if contains(vault.pinned_area, column, row) {
            return Some(self.vault_len());
        }
        let rows = vault
            .rows_area
            .filter(|&rows| contains(Some(rows), column, row))?;
        // The list's heading takes the first row.
        let offset = usize::from(row - rows.y).checked_sub(1)?;
        let at = vault.scroll + offset;
        if self.vault_shows_audit() {
            return (at < self.vault_len()).then_some(at);
        }
        self.shown_vault_entries().get(at).copied()
    }

    /// Whether a screen cell is on the integrations' "Vault ›".
    pub(in crate::app) fn on_vault_entry(&self, column: u16, row: u16) -> bool {
        !self.vault_open() && contains(self.integrations.vault.entry_area, column, row)
    }

    /// A click or a right click (`menu`) on the vault: an entry's menu,
    /// NEW SECRET on the search row's "+" (the vault's menu on a right
    /// click), or back to the list from the audit. Returns whether
    /// something happened.
    pub(in crate::app) fn click_vault(&mut self, column: u16, row: u16, menu: bool) -> bool {
        let Some(index) = self.vault_row_at(column, row) else {
            return false;
        };
        let at = Position::new(column, row);
        if self.vault_shows_audit() {
            if index == self.vault_len() {
                self.integrations.vault.showing_audit = false;
                return true;
            }
            return false;
        }
        if index == self.vault_len() && menu {
            return self.open_vault_menu(at);
        }
        if index == self.vault_len() {
            self.start_new_secret();
            return true;
        }
        self.integrations.vault.selected = index;
        self.open_vault_entry_menu(index, at)
    }

    /// Open NEW SECRET, which adds an entry to the vault.
    pub(in crate::app) fn start_new_secret(&mut self) {
        let form = crate::app::form_modal::SecretForm::default();
        self.open_form_dialog(crate::app::form_modal::FormKind::Secret(form));
    }

    /// A new entry was sent from NEW SECRET: its note shows once the
    /// screen comes back with it.
    pub(in crate::app) fn vault_entry_sent(&mut self) {
        self.integrations.vault.acted = true;
    }

    /// Send `action`, its note shown once the screen comes back with it.
    fn act_on_vault(&mut self, action: VaultAction) {
        self.integrations.vault.acted = true;
        self.send_vault(action);
    }

    fn send_vault(&mut self, action: VaultAction) {
        self.try_send_event(UiEvent::Vault(action));
    }

    fn vault_entry(&self, name: &str) -> Option<&VaultEntryView> {
        self.vault_entries().iter().find(|entry| entry.name == name)
    }
}
