//! The folder browser for a new project, dropped folders, and a project's
//! details.

use crate::app::folder_picker::FolderPicker;
use crate::app::{App, Dialog, NotificationType};
use crate::events::{ProjectSummary, UiEvent};
use std::path::PathBuf;

impl App {
    /// Ask for a folder, then open it as a project named after it.
    /// Browsing starts in the launch directory.
    pub(in crate::app) fn prompt_new_project(&mut self) {
        if self.start_folder_picker() {
            self.open_dialog(Dialog::FolderPicker);
        }
    }

    /// Ask for a folder for the channel form's "New project", over the
    /// form, which stays open underneath.
    pub(in crate::app) fn browse_folder_for_channel(&mut self) {
        if self.start_folder_picker() {
            self.replace_dialog(Dialog::FolderPicker);
        }
    }

    /// Open the folder browser at the launch directory. Returns whether
    /// it opened. The caller decides which dialog it stands in.
    fn start_folder_picker(&mut self) -> bool {
        let start = std::env::current_dir()
            .ok()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("/"));
        match FolderPicker::open(start) {
            Ok(picker) => {
                self.project_list.folder_picker = Some(picker);
                true
            }
            Err(e) => {
                self.notifications.show(Some((
                    format!("Cannot browse folders: {e}"),
                    NotificationType::Error,
                )));
                false
            }
        }
    }

    /// Open the folder browser for a new project, as Ctrl+N does.
    pub fn ask_for_project_folder(&mut self) {
        self.prompt_new_project();
    }

    /// Close the folder browser and open the folder as a project. Opened
    /// from the channel form, the form comes back and the screen stays
    /// where it is; the form selects the project once it is listed.
    pub(in crate::app) fn choose_project_folder(&mut self, folder: PathBuf) {
        let for_channel = self.channel_form.is_some();
        self.close_dialog();
        if for_channel {
            self.return_to_channel_form_with_folder(folder);
            return;
        }
        if let Some(tx) = &self.link.event_tx {
            let _ = tx.try_send(UiEvent::CreateProject {
                folder,
                switch: true,
            });
        }
    }

    /// Close the folder browser without creating a project. Opened from
    /// the channel form, the form comes back and no notice is shown.
    pub(in crate::app) fn cancel_folder_picker(&mut self) {
        let for_channel = self.channel_form.is_some();
        self.close_dialog();
        if for_channel {
            self.return_to_channel_form();
            return;
        }
        self.notifications
            .show(Some(("Cancelled".to_string(), NotificationType::Warning)));
    }

    /// A path was dropped on the window. A folder becomes a project named
    /// after it, with the same event the folder browser sends; anything
    /// else is refused with a notice. Returns whether a project was asked
    /// for.
    pub fn drop_path(&mut self, path: &std::path::Path) -> bool {
        if !path.is_dir() {
            self.notifications.show(Some((
                "Drop a folder to start a project".to_string(),
                NotificationType::Warning,
            )));
            return false;
        }
        let Some(tx) = &self.link.event_tx else {
            return false;
        };
        let event = UiEvent::CreateProject {
            folder: path.to_path_buf(),
            switch: true,
        };
        if tx.try_send(event).is_err() {
            self.notifications.show(Some((
                "Cannot add the project right now".to_string(),
                NotificationType::Error,
            )));
            return false;
        }
        true
    }

    /// Folder browser for a new project, while it is open.
    #[must_use]
    pub const fn folder_picker(&self) -> Option<&FolderPicker> {
        self.project_list.folder_picker.as_ref()
    }

    /// Keep the folder browser's highlight inside a list `visible_rows`
    /// tall, unless the wheel scrolled it, returning the first row to show.
    pub fn sync_folder_picker_scroll(&mut self, visible_rows: usize) -> usize {
        let Some(picker) = self.project_list.folder_picker.as_mut() else {
            return 0;
        };
        let scroll = self.panels.wheel.place(
            crate::app::wheel_views::WheelList::FolderPicker,
            (picker.scroll(), picker.selected()),
            (visible_rows, picker.rows().len()),
        );
        picker.set_scroll(scroll);
        scroll
    }

    /// Listed projects, in list order.
    #[must_use]
    pub fn projects(&self) -> &[ProjectSummary] {
        &self.project_list.projects
    }

    /// The project whose details are shown, while they are.
    #[must_use]
    pub fn project_info(&self) -> Option<&ProjectSummary> {
        if self.dialog() != Some(Dialog::ProjectInfo) {
            return None;
        }
        let key = self.project_list.project_info.as_deref()?;
        self.project_list
            .projects
            .iter()
            .find(|project| project.id == key)
    }

    /// Show the details of the project with key `key`.
    pub(in crate::app) fn show_project_info(&mut self, key: &str) {
        if !self
            .project_list
            .projects
            .iter()
            .any(|project| project.id == key)
        {
            self.notifications.show(Some((
                "No details for that project".to_string(),
                NotificationType::Warning,
            )));
            return;
        }
        self.open_dialog(Dialog::ProjectInfo);
        self.project_list.project_info = Some(key.to_string());
    }

    /// Show the details of the project the active agent is in.
    pub(in crate::app) fn show_active_project_info(&mut self) {
        match self.project_key_of_agent(&self.active_agent_id) {
            Some(key) => self.show_project_info(&key),
            None => {
                self.notifications.show(Some((
                    "No project is open".to_string(),
                    NotificationType::Warning,
                )));
            }
        }
    }
}
