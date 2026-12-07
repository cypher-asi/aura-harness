//! Opening the channel form from the app, keeping it in step with the
//! projects the session lists, and opening an edit again when the
//! session refuses its slug. Its keys, pastes and pointer are the dialog
//! host's (`form_modal`).

use super::ChannelForm;
use crate::app::form_modal::FormKind;
use crate::app::{App, NotificationType};
use crate::events::ProjectSummary;
use std::path::Path;

impl App {
    /// Send a read-only probe if the active New Channel folder changed.
    pub(in crate::app) fn apply_channel_folder_choice(&mut self) {
        if let Some(event) = self
            .channel_form_mut()
            .and_then(ChannelForm::apply_folder_choice)
        {
            if !self.try_send_event(event) {
                // No reply can arrive for an event the session never received.
                if let Some(form) = self.channel_form_mut() {
                    form.checking_folder = false;
                }
            }
        }
    }
    /// Open the new-channel form, empty, on its slug: no folder, no repo,
    /// agents in the cloud.
    pub(crate) fn start_new_channel(&mut self) {
        let mut form = ChannelForm::create(self.project_list.every());
        form.set_taken(self.slugs_but(""));
        self.open_form_dialog(FormKind::Channel(Box::new(form)));
    }

    /// Open the form on listed channel `channel_id`, filled with its
    /// slug, title, description, project and placement, to change them,
    /// on its title. Does nothing for a channel that is not listed.
    pub(crate) fn start_edit_channel(&mut self, channel_id: &str) {
        let Some(channel) = self.channels().iter().find(|c| c.id == channel_id) else {
            return;
        };
        let mut form = ChannelForm::edit(channel, self.project_list.every());
        form.set_taken(self.slugs_but(channel_id));
        let title = form.row_of(super::ChannelField::Title);
        self.open_form_dialog(FormKind::Channel(Box::new(form)));
        // Most edits are of the title; the slug is a Shift+Tab away.
        self.focus_form_field(title);
    }

    /// The slugs of the listed channels but `channel_id`, and of the new
    /// channels whose repos are being set up.
    fn slugs_but(&self, channel_id: &str) -> Vec<String> {
        (self.channels().iter())
            .filter(|channel| channel.id != channel_id)
            .map(|channel| channel.slug.clone())
            .chain(self.channel_setups().iter().map(|setup| setup.slug.clone()))
            .collect()
    }

    /// The open dialog is about to send its edit of a channel: keep a
    /// copy, to open again should the session refuse its slug.
    pub(in crate::app) fn keep_sent_channel_edit(&mut self) {
        let kept = match self.form.as_ref().map(|open| &open.kind) {
            Some(FormKind::Channel(form)) if form.is_edit() => Some(form.clone()),
            _ => None,
        };
        self.pending.sent_channel_edit = kept;
    }

    /// The session refused `slug` for the edit of channel `channel_id`:
    /// open the edit sent again, on its slug and saying why, unless
    /// another dialog is open or none was kept; then just say why.
    pub(in crate::app) fn channel_slug_refused(
        &mut self,
        channel_id: &str,
        slug: String,
        reason: String,
    ) {
        let kept = (self.pending.sent_channel_edit.take())
            .filter(|form| form.edits(channel_id) && self.dialog().is_none());
        let Some(mut form) = kept else {
            self.notifications
                .show(Some((reason, NotificationType::Error)));
            return;
        };
        form.set_projects(self.project_list.every());
        form.set_taken(self.slugs_but(channel_id));
        form.refuse_slug(slug, reason);
        let slug_row = form.row_of(super::ChannelField::Slug);
        self.open_form_dialog(FormKind::Channel(form));
        self.focus_form_field(slug_row);
    }

    /// Every project of the session, for a front end whose projects list
    /// holds only some of them: the channel form offers these.
    pub fn set_every_project(&mut self, projects: Vec<ProjectSummary>) {
        self.project_list.every = Some(projects);
        self.projects_changed_under_form();
    }

    /// The projects list changed: let the open form offer the new one.
    pub(in crate::app) fn projects_changed_under_channel_form(&mut self) {
        self.projects_changed_under_form();
    }

    /// The session opened `folder` as project `project_id`: the form
    /// waiting on that folder selects it once it is listed.
    pub(in crate::app) fn project_opened_under_channel_form(
        &mut self,
        folder: &Path,
        project_id: String,
    ) {
        if let Some(form) = self.channel_form_mut() {
            form.project_opened(folder, project_id);
            self.apply_channel_folder_choice();
        }
    }
}
