//! The channel form's project chooser: the projects it offers, and the
//! one it waits on after "New project" picked a folder.

use super::{folders_match, listed_choices, ChannelForm, FormMode, ProjectPick};
use crate::events::ProjectSummary;
use std::path::{Path, PathBuf};

impl ChannelForm {
    /// Remember `folder` until the project made from it is listed, and
    /// stay on "New project" meanwhile.
    pub(super) fn await_created_folder(&mut self, folder: PathBuf) {
        self.pick = ProjectPick::New;
        self.pending_folder = Some(folder);
        self.pending_project = None;
    }

    /// The session opened `folder` as project `project_id`: when it is the
    /// folder the form waits on, select that project once it is listed.
    pub(super) fn project_opened(&mut self, folder: &Path, project_id: String) {
        if self.pending_folder.as_deref() != Some(folder) {
            return;
        }
        self.pending_project = Some(project_id);
        self.claim_created_project();
    }

    /// Offer `projects` (and, while editing, the channel's own project),
    /// dropping a chosen project that is no longer among them.
    pub(super) fn set_projects(&mut self, projects: &[ProjectSummary]) {
        let mut choices = listed_choices(projects);
        if let FormMode::Edit {
            project: Some(own), ..
        } = &self.mode
        {
            if !choices.iter().any(|choice| choice.id == own.id) {
                choices.push(own.clone());
            }
        }
        self.choices = choices;
        self.claim_created_project();
        self.drop_vanished_project();
    }

    /// Select the project opened for the folder the form is waiting on,
    /// once it is listed: the one the session named, else one in that
    /// very folder.
    fn claim_created_project(&mut self) {
        let Some(folder) = self.pending_folder.clone() else {
            return;
        };
        let named = self.pending_project.as_deref();
        let id = self
            .choices
            .iter()
            .find(|choice| match named {
                Some(named) => choice.id == named,
                None => folders_match(&choice.folder, &folder),
            })
            .map(|choice| choice.id.clone());
        if let Some(id) = id {
            self.pick = ProjectPick::Listed(id);
            self.forget_pending();
        }
    }

    pub(super) fn drop_vanished_project(&mut self) {
        let ProjectPick::Listed(id) = &self.pick else {
            return;
        };
        if !self.choices.iter().any(|choice| choice.id == *id) {
            self.pick = ProjectPick::None;
            self.forget_pending();
        }
    }

    /// Choose the project after the chosen one, or the one before. "None"
    /// is first, "New project" is last, and the listed projects are
    /// between them. Leaving "New project" forgets a folder it was
    /// waiting on.
    pub(super) fn cycle_project(&mut self, forward: bool) {
        let listed = self.choices.len();
        let positions = listed + 2;
        let current = match &self.pick {
            ProjectPick::None => 0,
            ProjectPick::Listed(id) => self
                .choices
                .iter()
                .position(|choice| choice.id == *id)
                .map_or(0, |index| index + 1),
            ProjectPick::New => listed + 1,
        };
        let next = if forward {
            (current + 1) % positions
        } else {
            (current + positions - 1) % positions
        };
        let leaving_new = matches!(self.pick, ProjectPick::New) && next != listed + 1;
        let listed_id = next
            .checked_sub(1)
            .filter(|index| *index < listed)
            .map(|index| self.choices[index].id.clone());
        self.pick = match listed_id {
            Some(id) => ProjectPick::Listed(id),
            None if next == listed + 1 => ProjectPick::New,
            None => ProjectPick::None,
        };
        if leaving_new {
            self.forget_pending();
        }
    }

    fn forget_pending(&mut self) {
        self.pending_folder = None;
        self.pending_project = None;
    }
}
