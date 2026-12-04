//! Opening, driving and closing the channel form from the app.

use super::{ChannelField, ChannelForm};
use crate::app::{App, Dialog};
use crate::events::{ProjectSummary, UiEvent};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::path::{Path, PathBuf};

impl App {
    /// The channel form, while it is open.
    #[must_use]
    pub(crate) const fn channel_form(&self) -> Option<&ChannelForm> {
        self.channel_form.as_ref()
    }

    /// Open the new-channel form, empty, on its slug, with the project of
    /// the agent on screen before CHANNELS chosen.
    pub(crate) fn start_new_channel(&mut self) {
        let project = self.project_before_channels();
        self.open_channel_form(ChannelForm::create(self.project_list.every(), project));
    }

    /// Open the form on listed channel `channel_id`, filled with its
    /// title, description, project and placement, to change them. Does
    /// nothing for a channel that is not listed.
    pub(crate) fn start_edit_channel(&mut self, channel_id: &str) {
        let Some(channel) = self.channels().iter().find(|c| c.id == channel_id) else {
            return;
        };
        let form = ChannelForm::edit(channel, self.project_list.every());
        self.open_channel_form(form);
    }

    fn open_channel_form(&mut self, form: ChannelForm) {
        self.open_dialog(Dialog::ChannelForm);
        self.channel_form = Some(form);
    }

    /// The listed project of the agent on screen before CHANNELS took
    /// over (else of the agent on screen), if it has one.
    fn project_before_channels(&self) -> Option<String> {
        let agent_id = self.agent_before_channels();
        let project = self
            .agents
            .iter()
            .chain(&self.archived.items)
            .find(|agent| agent.id == agent_id)?
            .project_id
            .clone()?;
        self.project_list
            .every()
            .iter()
            .any(|listed| listed.id == project)
            .then_some(project)
    }

    /// Every project of the session, for a front end whose projects list
    /// holds only some of them: the channel form offers these.
    pub fn set_every_project(&mut self, projects: Vec<ProjectSummary>) {
        self.project_list.every = Some(projects);
        self.projects_changed_under_channel_form();
    }

    /// The projects list changed: let the open form offer the new one.
    pub(in crate::app) fn projects_changed_under_channel_form(&mut self) {
        if let Some(form) = self.channel_form.as_mut() {
            form.set_projects(self.project_list.every());
        }
    }

    /// The session opened `folder` as project `project_id`: the form
    /// waiting on that folder selects it once it is listed.
    pub(in crate::app) fn project_opened_under_channel_form(
        &mut self,
        folder: &Path,
        project_id: String,
    ) {
        if let Some(form) = self.channel_form.as_mut() {
            form.project_opened(folder, project_id);
        }
    }

    /// Close the form without sending anything.
    fn close_channel_form(&mut self) {
        self.close_dialog();
    }

    /// Paste `text` into the form's focused field.
    pub(in crate::app) fn paste_into_channel_form(&mut self, text: &str) {
        if let Some(form) = self.channel_form.as_mut() {
            form.insert(text);
        }
    }

    /// The folder browser the form opened picked `folder`. The form comes
    /// back and asks for the project, without switching to its agent, then
    /// selects it once it is listed.
    pub(in crate::app) fn return_to_channel_form_with_folder(&mut self, folder: PathBuf) {
        self.open_dialog(Dialog::ChannelForm);
        if !self.try_send_event(UiEvent::CreateProject {
            folder: folder.clone(),
            switch: false,
        }) {
            return;
        }
        if let Some(form) = self.channel_form.as_mut() {
            form.await_created_folder(folder);
        }
    }

    /// The folder browser the form opened was closed with no folder. The
    /// form comes back as it was.
    pub(in crate::app) fn return_to_channel_form(&mut self) {
        self.open_dialog(Dialog::ChannelForm);
    }

    /// Keys while the form is open, as the channel form's module docs
    /// list them.
    pub(in crate::app) fn handle_channel_form_key(&mut self, key: KeyEvent) {
        let Some(form) = self.channel_form.as_ref() else {
            self.close_dialog();
            return;
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let open_picker = key.code == KeyCode::Enter
            && !ctrl
            && form.focus == ChannelField::Project
            && form.is_new_project();
        if open_picker {
            self.browse_folder_for_channel();
            return;
        }
        let Some(form) = self.channel_form.as_mut() else {
            self.close_dialog();
            return;
        };
        match key.code {
            KeyCode::Esc => self.close_channel_form(),
            KeyCode::Enter if ctrl || form.focus == ChannelField::Placement => {
                self.submit_channel_form();
            }
            KeyCode::Enter | KeyCode::Tab | KeyCode::Down => form.move_focus(true),
            KeyCode::BackTab | KeyCode::Up => form.move_focus(false),
            _ => {
                form.edit_key(key);
            }
        }
    }

    /// Send the form and close it, or, while it refuses to, put the
    /// cursor on the field to fix and keep the form open.
    fn submit_channel_form(&mut self) {
        let Some(form) = self.channel_form.as_mut() else {
            return;
        };
        match form.submission() {
            Ok(event) => {
                self.close_channel_form();
                self.try_send_event(event);
            }
            Err(field) => form.focus = field,
        }
    }
}
