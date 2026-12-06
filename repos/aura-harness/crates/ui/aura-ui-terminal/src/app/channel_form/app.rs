//! Opening the channel form from the app, and keeping it in step with
//! the projects the session lists. Its keys, pastes and pointer are the
//! dialog host's (`form_modal`).

use super::ChannelForm;
use crate::app::form_modal::FormKind;
use crate::app::App;
use crate::events::ProjectSummary;
use std::path::Path;

impl App {
    /// Open the new-channel form, empty, on its slug: no folder, no repo,
    /// agents in the cloud.
    pub(crate) fn start_new_channel(&mut self) {
        let form = ChannelForm::create(self.project_list.every());
        self.open_form_dialog(FormKind::Channel(Box::new(form)));
    }

    /// Open the form on listed channel `channel_id`, filled with its
    /// title, description, project and placement, to change them. Does
    /// nothing for a channel that is not listed.
    pub(crate) fn start_edit_channel(&mut self, channel_id: &str) {
        let Some(channel) = self.channels().iter().find(|c| c.id == channel_id) else {
            return;
        };
        let form = ChannelForm::edit(channel, self.project_list.every());
        self.open_form_dialog(FormKind::Channel(Box::new(form)));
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
        }
    }
}
