//! The channel form as the dialog host shows it: its fields as the
//! modal's rows, what each says under it, and its choices.

use super::{ChannelField, ChannelForm, FormMode, FOLDER_HINT, FOLDER_REQUIRED, NEW_PROJECT_HINT};
use crate::app::form_modal::{CreateForm, FieldText, FormAction};
use crate::events::{TargetBranchSource, UiEvent};
use crate::host::PlacementView;
use std::path::PathBuf;
use zui::kit::ModalField;

/// What the edit form says under the project while agents are to run in
/// the cloud without one.
pub(crate) const CLOUD_NEEDS_PROJECT: &str = "Needs a project: choose one above";

/// How a channel's placement reads, in the form and in INFO.
pub(crate) const fn placement_name(placement: PlacementView) -> &'static str {
    match placement {
        PlacementView::Local => "Locally",
        PlacementView::Cloud => "In the cloud",
    }
}

impl ChannelForm {
    /// The slug's row: refused while what is typed would be, saying why.
    fn slug_field(&self) -> ModalField {
        ModalField::text(ChannelField::Slug.label())
            .required()
            .error(self.slug_refusal())
    }

    /// The title's row: an empty one shows what it becomes, the slug of
    /// a new channel or the title of one being edited.
    fn title_field(&self) -> ModalField {
        let placeholder = match self.mode() {
            FormMode::Create => self.text(ChannelField::Slug).to_string(),
            FormMode::Edit { title, .. } => title.clone(),
        };
        ModalField::text(ChannelField::Title.label()).placeholder(placeholder)
    }

    /// The folder's row: the chosen project's folder under it, what to do
    /// on "New project" (then the folder picked while its project is
    /// listed), and with neither, for a new channel, that it needs one
    /// ([`FOLDER_REQUIRED`] once a submit was refused), and blank for an
    /// edited channel's "None", so the box keeps its height.
    fn project_field(&self) -> ModalField {
        let detail = if self.is_new_project() {
            self.pending_folder()
                .map_or_else(|| NEW_PROJECT_HINT.to_string(), |f| f.display().to_string())
        } else if let Some(folder) = self.selected_folder() {
            folder.display().to_string()
        } else if self.is_edit() {
            String::new()
        } else {
            FOLDER_HINT.to_string()
        };
        let error = if self.pending_folder().is_some() {
            Some("No matching project yet; choose another folder or wait for it to open".into())
        } else if self.checking_folder && self.submit_tried {
            Some("Checking folder…".to_string())
        } else if self.folder_missing() {
            Some(FOLDER_REQUIRED.to_string())
        } else {
            let needs = self.is_edit() && self.cloud_without_project() && !self.is_new_project();
            needs.then(|| CLOUD_NEEDS_PROJECT.to_string())
        };
        ModalField::choice(ChannelField::Project.label(), self.project_label())
            .detail(Some(detail))
            .error(error)
    }

    /// The target branch's row: empty shows what it detects (or, for a
    /// new channel, that it detects one), and under it what to know: a
    /// branch origin lacks, or another channel on the repo naming it.
    fn target_field(&self) -> ModalField {
        let placeholder = match self.target() {
            Some(target) if target.source != TargetBranchSource::Setting => {
                format!("{} ({})", target.branch, target.source.label())
            }
            _ => "origin's default branch".to_string(),
        };
        let detail = match self.target() {
            Some(target) if target.note.is_some() => target.note.clone(),
            Some(target) => Some(format!("Its merge queue lands on {}", target.branch)),
            None => Some("Its merge queue lands on it; empty detects it".to_string()),
        };
        ModalField::text(ChannelField::TargetBranch.label())
            .placeholder(placeholder)
            .detail(detail)
    }

    /// Where agents run, and what that means for the members it starts.
    fn placement_field(&self) -> ModalField {
        let detail = match self.placement() {
            PlacementView::Local => "New members run on this computer",
            PlacementView::Cloud => "Each new member runs on a cloud machine of its own",
        };
        ModalField::choice(
            ChannelField::Placement.label(),
            placement_name(self.placement()),
        )
        .detail(Some(detail.to_string()))
    }
}

impl CreateForm for ChannelForm {
    fn title(&self) -> String {
        match self.mode() {
            FormMode::Create => "NEW CHANNEL".to_string(),
            FormMode::Edit { slug, .. } => format!("EDIT #{slug}"),
        }
    }

    fn confirm_label(&self) -> &'static str {
        if self.is_edit() {
            "Save"
        } else {
            "Create"
        }
    }

    fn fields(&self) -> Vec<ModalField> {
        self.rows()
            .iter()
            .map(|field| match field {
                ChannelField::Slug => self.slug_field(),
                ChannelField::Title => self.title_field(),
                ChannelField::Description => ModalField::text(field.label()),
                ChannelField::Project => self.project_field(),
                ChannelField::Repo => self.repo_field(),
                ChannelField::RepoUrl => self.repo_url_field(),
                ChannelField::TargetBranch => self.target_field(),
                ChannelField::Placement => self.placement_field(),
            })
            .collect()
    }

    fn text(&self, field: usize) -> Option<&FieldText> {
        self.field(self.field_at(field)?)
    }

    fn text_mut(&mut self, field: usize) -> Option<&mut FieldText> {
        let field = self.field_at(field)?;
        if !self.is_focusable(field) {
            return None;
        }
        self.field_mut(field)
    }

    fn lowercase(&self, field: usize) -> bool {
        self.field_at(field) == Some(ChannelField::Slug)
    }

    fn cycle(&mut self, field: usize, forward: bool) {
        match self.field_at(field) {
            Some(ChannelField::Project) => self.cycle_project(forward),
            Some(ChannelField::Repo) => self.cycle_repo(forward),
            // Two choices: either way is the other one.
            Some(ChannelField::Placement) => self.placement = self.placement.flipped(),
            _ => {}
        }
    }

    fn action(&self, field: usize) -> Option<FormAction> {
        (self.field_at(field) == Some(ChannelField::Project)).then_some(FormAction::BrowseFolder)
    }

    fn folder_picked(&mut self, folder: PathBuf) -> Option<UiEvent> {
        self.await_created_folder(folder.clone());
        self.claim_created_project();
        if self.project().is_some() {
            return None;
        }
        Some(UiEvent::CreateProject {
            folder,
            switch: false,
        })
    }

    fn submit(&mut self) -> Result<UiEvent, usize> {
        self.submit_tried = true;
        self.submission().map_err(|field| self.row_of(field))
    }
}
