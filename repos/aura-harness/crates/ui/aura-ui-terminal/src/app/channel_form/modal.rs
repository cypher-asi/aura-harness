//! The channel form as the dialog host shows it: its fields as the
//! modal's rows, what each says under it, and its choices.

use super::{ChannelField, ChannelForm, FormMode, NEW_PROJECT_HINT, SLUG_HINT};
use crate::app::form_modal::{CreateForm, FieldText, FormAction};
use crate::events::{TargetBranchSource, UiEvent};
use crate::host::PlacementView;
use std::path::PathBuf;
use zui_kit::ModalField;

/// What the form says under the project while agents are to run in the
/// cloud without one.
pub(crate) const CLOUD_NEEDS_PROJECT: &str = "Needs a project: choose one above";

/// How a channel's placement reads, in the form and in INFO.
pub(crate) const fn placement_name(placement: PlacementView) -> &'static str {
    match placement {
        PlacementView::Local => "Locally",
        PlacementView::Cloud => "In the cloud",
    }
}

impl ChannelForm {
    /// The slug's row: refused while what is typed would be.
    fn slug_field(&self) -> ModalField {
        let refused =
            !self.is_edit() && !self.slug_is_valid() && !self.text(ChannelField::Slug).is_empty();
        ModalField::text(ChannelField::Slug.label())
            .required()
            .disabled(self.is_edit())
            .error(refused.then(|| SLUG_HINT.to_string()))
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

    /// The project's row: the chosen one's folder under it, what to do on
    /// "New project" (then the folder picked while its project is
    /// listed), and blank for "None", so the box keeps its height.
    fn project_field(&self) -> ModalField {
        let detail = if self.is_new_project() {
            self.pending_folder()
                .map_or_else(|| NEW_PROJECT_HINT.to_string(), |f| f.display().to_string())
        } else {
            self.project()
                .map(|project| project.folder.clone())
                .unwrap_or_default()
        };
        let needs = self.cloud_without_project() && !self.is_new_project();
        ModalField::choice(ChannelField::Project.label(), self.project_label())
            .detail(Some(detail))
            .error(needs.then(|| CLOUD_NEEDS_PROJECT.to_string()))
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
        let shown: &[ChannelField] = if self.is_edit() {
            &ChannelField::ALL
        } else {
            &ChannelField::CREATE
        };
        shown
            .iter()
            .copied()
            .map(|field| match field {
                ChannelField::Slug => self.slug_field(),
                ChannelField::Title => self.title_field(),
                ChannelField::Description => ModalField::text(field.label()),
                ChannelField::Project => self.project_field(),
                ChannelField::TargetBranch => self.target_field(),
                ChannelField::Placement => self.placement_field(),
            })
            .collect()
    }

    fn text(&self, field: usize) -> Option<&FieldText> {
        self.field(ChannelField::from_index(field)?)
    }

    fn text_mut(&mut self, field: usize) -> Option<&mut FieldText> {
        let field = ChannelField::from_index(field)?;
        if !self.is_focusable(field) {
            return None;
        }
        self.field_mut(field)
    }

    fn lowercase(&self, field: usize) -> bool {
        ChannelField::from_index(field) == Some(ChannelField::Slug)
    }

    fn cycle(&mut self, field: usize, forward: bool) {
        match ChannelField::from_index(field) {
            Some(ChannelField::Project) => self.cycle_project(forward),
            // Two choices: either way is the other one.
            Some(ChannelField::Placement) => self.placement = self.placement.flipped(),
            _ => {}
        }
    }

    fn action(&self, field: usize) -> Option<FormAction> {
        let new_project =
            ChannelField::from_index(field) == Some(ChannelField::Project) && self.is_new_project();
        new_project.then_some(FormAction::BrowseFolder)
    }

    fn folder_picked(&mut self, folder: PathBuf) -> Option<UiEvent> {
        self.await_created_folder(folder.clone());
        Some(UiEvent::CreateProject {
            folder,
            switch: false,
        })
    }

    fn submit(&mut self) -> Result<UiEvent, usize> {
        self.submission().map_err(ChannelField::index)
    }
}
