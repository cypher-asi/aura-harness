//! NEW PROJECT: the folder a project's agents work in, typed or picked
//! with the folder browser. It starts at the launch folder; `~` stands
//! for the home folder. Confirm opens the folder as a project and shows
//! its agent, as the folder browser does on its own.

use super::{CreateForm, FieldText, FormAction};
use crate::events::UiEvent;
use std::path::{Path, PathBuf};
use zui::kit::ModalField;

/// The folder's field.
const FOLDER: usize = 0;
/// The row that opens the folder browser.
const BROWSE: usize = 1;

/// What the form says under a path that is no folder.
pub(crate) const NOT_A_FOLDER: &str = "Not a folder";

/// The new-project form's state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ProjectForm {
    folder: FieldText,
    /// Whether the last confirm found no folder at the path
    refused: bool,
}

impl ProjectForm {
    /// A form on `start`.
    pub(crate) fn new(start: &Path) -> Self {
        Self {
            folder: FieldText::at_end(&start.display().to_string()),
            refused: false,
        }
    }

    /// The path typed, `~` the home folder.
    fn path(&self) -> PathBuf {
        let typed = self.folder.text.trim();
        let home = dirs::home_dir();
        match (typed.strip_prefix('~'), home) {
            (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with('/') => {
                home.join(rest.trim_start_matches('/'))
            }
            _ => PathBuf::from(typed),
        }
    }
}

impl CreateForm for ProjectForm {
    fn title(&self) -> String {
        "NEW PROJECT".to_string()
    }

    fn fields(&self) -> Vec<ModalField> {
        vec![
            ModalField::text("Folder")
                .required()
                .error(self.refused.then(|| NOT_A_FOLDER.to_string())),
            ModalField::action("Browse folders…"),
        ]
    }

    fn text(&self, field: usize) -> Option<&FieldText> {
        (field == FOLDER).then_some(&self.folder)
    }

    fn text_mut(&mut self, field: usize) -> Option<&mut FieldText> {
        (field == FOLDER).then_some(&mut self.folder)
    }

    fn action(&self, field: usize) -> Option<FormAction> {
        (field == BROWSE).then_some(FormAction::BrowseFolder)
    }

    fn edited(&mut self, _field: usize) {
        self.refused = false;
    }

    fn folder_picked(&mut self, folder: PathBuf) -> Option<UiEvent> {
        self.folder = FieldText::at_end(&folder.display().to_string());
        self.refused = false;
        None
    }

    fn submit(&mut self) -> Result<UiEvent, usize> {
        let folder = self.path();
        // A stat of one path, as the folder browser lists folders.
        if !folder.is_dir() {
            self.refused = true;
            return Err(FOLDER);
        }
        Ok(UiEvent::CreateProject {
            folder,
            switch: true,
        })
    }
}
