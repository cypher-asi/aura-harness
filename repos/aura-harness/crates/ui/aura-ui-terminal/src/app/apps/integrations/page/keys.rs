//! Keys on an integration's page, as zui-kit's `FormPanel` takes them:
//! Tab, Up and Down move, Left and Right cycle a choice, Enter goes on or
//! saves, Ctrl+Enter saves, Esc cancels the edits or, with none, closes
//! the page. What they leave edits the focused text field. Pastes go
//! into that field.

use super::SAVING;
use crate::app::context_menu::MenuItem;
use crate::app::form_modal::{FormAction, FormOutcome};
use crate::app::App;
use crate::events::{IntegrationAction, UiEvent};
use crossterm::event::KeyEvent;

impl App {
    /// A key while an integration's page is on screen. Returns whether
    /// the page took it: every key does, while it is shown.
    pub(in crate::app) fn integration_page_key(&mut self, key: KeyEvent) -> bool {
        if !self.integration_draws_center() {
            return false;
        }
        let outcome = self
            .integrations
            .page
            .as_mut()
            .map(|page| page.form.key(key));
        if let Some(outcome) = outcome {
            self.integration_page_outcome(outcome);
        }
        true
    }

    /// Paste `text` into the page's focused text field. Returns whether
    /// the page is on screen to take it.
    pub(in crate::app) fn paste_into_integration_page(&mut self, text: &str) -> bool {
        if !self.integration_draws_center() {
            return false;
        }
        if let Some(page) = self.integrations.page.as_mut() {
            page.form.paste(text);
        }
        self.request_redraw();
        true
    }

    /// Do what a key or a press on the page came to.
    pub(in crate::app) fn integration_page_outcome(&mut self, outcome: FormOutcome) {
        match outcome {
            FormOutcome::Stay => {}
            FormOutcome::Close => self.cancel_integration_page(),
            FormOutcome::Send(UiEvent::Integration { id, action }) => {
                self.save_integration_page(&id, action);
            }
            FormOutcome::Send(_) => {}
            FormOutcome::Run(action) => self.run_integration_page_action(action),
        }
        self.request_redraw();
    }

    /// Send a Save and say so until its note comes back.
    fn save_integration_page(&mut self, id: &str, action: IntegrationAction) {
        if let Some(page) = self.integrations.page.as_mut() {
            page.saving = true;
            if let Some(form) = page.integration_mut() {
                form.set_status(Some(SAVING.to_string()));
            }
        }
        self.act_on_integration(id, action);
    }

    /// Cancel: put the stored values back, or, with nothing changed,
    /// close the page.
    fn cancel_integration_page(&mut self) {
        let Some(page) = self.integrations.page.as_mut() else {
            return;
        };
        let changed = page.form.kind.form().changed();
        match page.integration().map(|form| form.view().clone()) {
            Some(view) if changed => page.reload(view),
            _ => self.close_integration_page(),
        }
    }

    /// Test or Disconnect, from their rows.
    fn run_integration_page_action(&mut self, action: FormAction) {
        let Some(id) = self.integration_page_id().map(str::to_owned) else {
            return;
        };
        match action {
            FormAction::Test => self.run_integration_item(MenuItem::Test, &id),
            FormAction::Disconnect => self.run_integration_item(MenuItem::Disconnect, &id),
            FormAction::BrowseFolder => {}
        }
    }
}
