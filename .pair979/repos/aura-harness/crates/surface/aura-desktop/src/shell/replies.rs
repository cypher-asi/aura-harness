//! What the window says back after doing an [`super::Effect`] for a tab:
//! an editor closed, files picked, text put on the clipboard.

use super::Shell;
use std::path::PathBuf;

impl Shell {
    /// The editor a tab (by id) opened on `path` exited.
    pub fn editor_closed(&mut self, tab: u64, path: PathBuf, result: Result<(), String>) {
        if let Some(tab) = self.tabs.by_id_mut(tab) {
            tab.tui
                .editor_closed(path, &result.map_err(std::io::Error::other));
        }
        self.dirty = true;
    }

    /// The files the picker opened for `tab` gave back, attached to the
    /// message its input holds; none when the picker was closed.
    pub fn files_picked(&mut self, tab: u64, paths: &[PathBuf]) {
        if let Some(tab) = self.tabs.by_id_mut(tab) {
            if !paths.is_empty() {
                tab.tui.attach_paths(paths);
            }
        }
        self.dirty = true;
    }

    /// The picker opened for `tab` failed, for `why`: its input asks for
    /// a path instead.
    pub fn picker_failed(&mut self, tab: u64, why: &str) {
        if let Some(tab) = self.tabs.by_id_mut(tab) {
            tab.tui.attach_picker_failed(why);
        }
        self.dirty = true;
    }

    /// How putting `chars` characters on the clipboard went.
    pub fn copied(&mut self, chars: usize, result: Result<(), String>) {
        let result = result.map_err(std::io::Error::other);
        self.tabs.front_mut().tui.notify_copied(chars, &result);
        self.dirty = true;
    }
}
