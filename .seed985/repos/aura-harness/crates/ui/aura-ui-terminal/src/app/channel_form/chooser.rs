//! The channel form's project chooser: the projects it offers, and the
//! one it waits on after "New project" picked a folder.

use super::{comparable_path, listed_choices, ChannelForm, FormMode, ProjectPick};
use crate::events::ProjectSummary;
use std::path::{Path, PathBuf};

impl ChannelForm {
    /// Forget the prior selection even when the new pick names the same path.
    fn invalidate_checkout(&mut self) {
        self.checkout_probe = None;
        self.checking_folder = false;
        self.detected_checkout = None;
    }

    /// Reconcile the probe with the chosen folder after a chooser or list change.
    pub(super) fn apply_folder_choice(&mut self) -> Option<crate::events::UiEvent> {
        use std::sync::atomic::{AtomicU64, Ordering};
        // Replies can outlive a closed form (and a new form on the same folder).
        static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);
        if self.is_edit() {
            return None;
        }
        let folder = self.selected_folder();
        if folder == self.checkout_probe.as_ref().map(|(_, p)| p.as_path()) {
            return None;
        }
        let folder = folder.map(Path::to_owned);
        self.invalidate_checkout();
        let folder = folder?;
        let generation = NEXT_GENERATION.fetch_add(1, Ordering::Relaxed);
        self.checking_folder = true;
        self.checkout_probe = Some((generation, folder.clone()));
        Some(crate::events::UiEvent::ChannelProject(
            crate::events::ChannelProjectEvent::ProbeCheckout { generation, folder },
        ))
    }

    pub(in crate::app) fn checkout_probed(
        &mut self,
        generation: u64,
        folder: PathBuf,
        root: Option<PathBuf>,
    ) {
        if self.checking_folder && self.checkout_probe.as_ref() == Some(&(generation, folder)) {
            self.checking_folder = false;
            self.detected_checkout = root;
        }
    }
    /// Remember `folder` until the project made from it is listed, and
    /// stay on "New project" meanwhile.
    pub(super) fn await_created_folder(&mut self, folder: PathBuf) {
        self.invalidate_checkout();
        self.working_folder = None;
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
    pub(crate) fn set_projects(&mut self, projects: &[ProjectSummary]) {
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

    /// Resolve a picked directory to its deepest enclosing registered root.
    pub(super) fn claim_created_project(&mut self) {
        let Some(folder) = self.pending_folder().and_then(comparable_path) else {
            return;
        };
        let matched = self
            .choices
            .iter()
            .filter_map(|choice| {
                let root = comparable_path(Path::new(&choice.folder))?;
                folder.starts_with(&root).then_some((choice, root))
            })
            .max_by_key(|(choice, root)| {
                (
                    root.components().count(),
                    Some(&choice.id) == self.pending_project.as_ref(),
                )
            });
        if let Some((choice, root)) = matched {
            self.pick = ProjectPick::Listed(choice.id.clone());
            self.working_folder = (folder != root).then_some(folder);
            self.forget_pending();
        }
    }

    pub(super) fn drop_vanished_project(&mut self) {
        let ProjectPick::Listed(id) = &self.pick else {
            return;
        };
        if !self.choices.iter().any(|choice| choice.id == *id) {
            self.pick = ProjectPick::None;
            self.working_folder = None;
            self.forget_pending();
        }
    }

    /// Choose the project after the chosen one, or the one before. "None"
    /// is first, "New project" is last, and the listed projects are
    /// between them. Leaving "New project" forgets a folder it was
    /// waiting on.
    pub(super) fn cycle_project(&mut self, forward: bool) {
        self.invalidate_checkout();
        self.working_folder = None;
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
