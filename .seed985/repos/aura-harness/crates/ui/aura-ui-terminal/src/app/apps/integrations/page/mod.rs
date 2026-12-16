//! An integration's page: a left click on its row in INTEGRATIONS shows
//! its details in the main panel, edited in place through the zui kit's
//! `FormPanel` ([`form::IntegrationForm`] hosted as an
//! [`OpenForm`] in [`FormPlace::Page`]), as a Settings area's page shows
//! beside its list.
//!
//! - **Saving.** Save sends one `IntegrationAction::Save` with only what
//!   changed, and says "Saving…" until the list brings its note: the form
//!   then reloads clean, or keeps the edits and says the error.
//! - **Cancelling.** Cancel, or Esc while something changed, puts the
//!   stored values back. Esc with nothing changed closes the page.
//! - **A new list.** A clean form reloads from it; an edited one keeps
//!   what is typed and takes only its facts. An integration no longer
//!   listed closes its page.
//!
//! `keys` and `pointer` route the keys and the pointer to it while it is
//! on screen ([`App::integration_draws_center`]).

pub(crate) mod form;
mod keys;
mod pointer;

use super::IntegrationsState;
use crate::app::form_modal::{FormKind, OpenForm};
use crate::app::line_select::drag::LineParts;
use crate::app::{AgentsTab, App};
use crate::events::IntegrationView;
use form::IntegrationForm;
use ratatui::layout::Rect;

/// What the status line says while a Save waits for its answer.
pub(crate) const SAVING: &str = "Saving…";

/// The page on screen: its integration's form and where it was drawn.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct IntegrationPage {
    pub(crate) form: OpenForm,
    /// Whether a Save was sent and its note has not come back
    pub(crate) saving: bool,
    /// The panel rows scrolled off the top, by the wheel or to keep the
    /// focus in view
    pub(crate) scroll: u16,
    /// What had the keys when it was drawn last: a focus moved since is
    /// scrolled into view
    pub(crate) shown_focus: Option<zui::kit::ModalFocus>,
    /// The panel's body as drawn last frame, for the pointer
    pub(crate) area: Option<Rect>,
}

impl IntegrationPage {
    fn new(view: IntegrationView) -> Self {
        Self {
            form: OpenForm::page(FormKind::Integration(Box::new(IntegrationForm::new(view)))),
            saving: false,
            scroll: 0,
            shown_focus: None,
            area: None,
        }
    }

    /// The integration's form.
    pub(crate) fn integration(&self) -> Option<&IntegrationForm> {
        match &self.form.kind {
            FormKind::Integration(form) => Some(form),
            _ => None,
        }
    }

    fn integration_mut(&mut self) -> Option<&mut IntegrationForm> {
        match &mut self.form.kind {
            FormKind::Integration(form) => Some(form),
            _ => None,
        }
    }

    /// The id of the integration it shows.
    pub(crate) fn id(&self) -> &str {
        self.integration().map_or("", IntegrationForm::id)
    }

    /// The form afresh from `view`, its values as stored, the keys where
    /// they were.
    fn reload(&mut self, view: IntegrationView) {
        let focus = self.form.focused_field();
        let mut fresh = Self::new(view);
        fresh.scroll = self.scroll;
        fresh.form.drawn = self.form.drawn.take();
        if let Some(field) = focus {
            fresh.form.focus(field);
        }
        *self = fresh;
    }
}

impl IntegrationsState {
    /// The page on screen, if any.
    pub(crate) const fn page(&self) -> Option<&IntegrationPage> {
        self.page.as_ref()
    }
}

impl App {
    /// Whether INTEGRATIONS shows an integration's page in the main
    /// panel: one is picked and the VAULT screen is not open.
    #[must_use]
    pub(crate) fn integration_draws_center(&self) -> bool {
        self.shell_app().is_home()
            && self.agents_tab == AgentsTab::Integrations
            && self.integrations.page.is_some()
            && !self.vault_open()
    }

    /// Whether a page fills the chat column down to the footer, with no
    /// input or rows under it: Profile's, Settings' or an integration's.
    #[must_use]
    pub(crate) fn page_in_chat_column(&self) -> bool {
        !self.shell_app().is_home() || self.integration_draws_center()
    }

    /// The page shown, for the renderer.
    pub(crate) fn integration_page(&self) -> Option<&IntegrationPage> {
        self.integrations.page()
    }

    /// The page shown, to record where it was drawn.
    pub(crate) fn integration_page_mut(&mut self) -> Option<&mut IntegrationPage> {
        self.integrations.page.as_mut()
    }

    /// The id of the integration whose page is open, if one is.
    #[must_use]
    pub fn integration_page_id(&self) -> Option<&str> {
        self.integrations.page.as_ref().map(IntegrationPage::id)
    }

    /// Show the page of the integration at `index`, highlighted in the
    /// list. Its own page shown already stays as it is.
    pub(in crate::app) fn open_integration_page(&mut self, index: usize) {
        self.select_integration(index);
        let Some(view) = self.integrations.rows.get(index).cloned() else {
            return;
        };
        if self.integration_page_id() == Some(view.id.as_str()) {
            return;
        }
        self.leave_list_search();
        self.integrations.page = Some(IntegrationPage::new(view));
        self.request_redraw();
    }

    /// Close the page: nothing is picked, the main panel says so.
    pub(in crate::app) fn close_integration_page(&mut self) {
        self.end_field_drag();
        self.integrations.page = None;
        self.request_redraw();
    }

    /// The page after a new list: the answer to a Save on it, a clean
    /// form reloaded, an edited one's facts, or the page closed when its
    /// integration is gone. `seen` is the newest note before the list.
    pub(super) fn refresh_integration_page(&mut self, seen: u64) {
        let Some(page) = self.integrations.page.as_mut() else {
            return;
        };
        let Some(view) = self
            .integrations
            .rows
            .iter()
            .find(|row| row.id == page.id())
        else {
            self.close_integration_page();
            return;
        };
        let view = view.clone();
        let answer = view.note.as_ref().filter(|note| note.seq > seen).cloned();
        match answer.filter(|_| page.saving) {
            Some(note) if !note.ok => {
                page.saving = false;
                if let Some(form) = page.integration_mut() {
                    form.set_view(view);
                    form.set_status(Some(note.text));
                }
            }
            Some(_) => page.reload(view),
            None if page.form.kind.form().changed() || page.saving => {
                if let Some(form) = page.integration_mut() {
                    form.set_view(view);
                }
            }
            None => page.reload(view),
        }
    }

    /// Text field `field` of the page, to edit it.
    pub(crate) fn page_line_parts(&mut self, field: usize) -> Option<LineParts<'_>> {
        let page = self.integrations.page.as_mut()?;
        Some(page.form.kind.form_mut().text_mut(field)?.parts())
    }

    /// Give the keys to field `field` of the page.
    pub(crate) fn focus_page_field(&mut self, field: usize) {
        self.leave_list_search();
        if let Some(page) = self.integrations.page.as_mut() {
            page.form.focus(field);
        }
    }

    /// The page's text field with the keys, while it is on screen.
    pub(crate) fn focused_page_field(&self) -> Option<usize> {
        if !self.integration_draws_center() {
            return None;
        }
        let open = &self.integrations.page.as_ref()?.form;
        let field = open.focused_field()?;
        open.kind.form().text(field).map(|_| field)
    }

    /// The text of the page's field `field` changed under the pointer or
    /// the menu.
    pub(crate) fn page_field_edited(&mut self, field: usize) {
        if let Some(page) = self.integrations.page.as_mut() {
            page.form.kind.form_mut().edited(field);
        }
    }

    /// Whether the page's field `field` holds a secret.
    pub(crate) fn page_field_is_secret(&self, field: usize) -> bool {
        self.integrations
            .page
            .as_ref()
            .is_some_and(|page| page.form.kind.form().is_secret(field))
    }
}
