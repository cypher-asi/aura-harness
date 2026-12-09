//! What Notes keeps of its own between runs, in `<data dir>/notes/
//! config.json`: the roots, the Notes area of Settings and which notes
//! the sidekick may edit. Written atomically after each change.

use aura_core_notes::settings::NotesSettings;
use aura_core_notes::NoteRef;
use aura_store_notes::atomic::write_atomic;
use aura_store_notes::{Root, Roots};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The file's name in the notes folder.
const FILE: &str = "config.json";

/// What Notes keeps between runs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct NotesConfig {
    /// The roots, in the list's order
    pub(crate) roots: Vec<Root>,
    /// The Notes area of Settings
    pub(crate) settings: NotesSettings,
    /// Notes whose "Let the sidekick edit this note" is on
    pub(crate) edit_on: BTreeSet<NoteRef>,
}

impl NotesConfig {
    /// The config in `dir`; the defaults when there is none or it can't
    /// be read (logged: a broken file must not lock Notes).
    pub(crate) fn load(dir: &Path) -> Self {
        let path = dir.join(FILE);
        match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                tracing::warn!(%error, "notes config unreadable; starting from defaults");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    /// Write it to `dir`.
    pub(crate) fn save(&self, dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
        let json = serde_json::to_vec_pretty(self).map_err(|e| format!("encoding: {e}"))?;
        write_atomic(&dir.join(FILE), &json).map_err(|e| e.to_string())
    }

    /// The roots as a [`Roots`].
    pub(crate) fn roots(&self) -> Roots {
        Roots::new(self.roots.clone())
    }

    /// Add the folder `dir` as a root unless it is one; returns whether
    /// it was added.
    pub(crate) fn add_root(&mut self, dir: PathBuf) -> bool {
        let mut roots = self.roots();
        let name = dir
            .file_name()
            .map_or_else(|| "notes".to_owned(), |n| n.to_string_lossy().into_owned());
        let Ok(id) = roots.fresh_id(&name) else {
            return false;
        };
        let added = roots.add(Root::new(id, dir));
        self.roots = roots.all().to_vec();
        added
    }

    /// `from` moved to `to`: its edit switch (and those of the notes in
    /// it, for a folder) follow.
    pub(crate) fn moved(&mut self, from: &NoteRef, to: &NoteRef) {
        let moved: Vec<NoteRef> = self
            .edit_on
            .iter()
            .filter(|note| note.root == from.root && note.path.starts_with(&from.path))
            .cloned()
            .collect();
        for old in moved {
            self.edit_on.remove(&old);
            let rest = &old.path.as_str()[from.path.as_str().len()..];
            if let Ok(path) = aura_core_notes::NotePath::new(&format!("{}{rest}", to.path)) {
                self.edit_on.insert(NoteRef::new(to.root.clone(), path));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_config_round_trips_and_a_broken_one_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = NotesConfig::default();
        assert!(config.add_root(dir.path().join("My Notes")));
        assert!(!config.add_root(dir.path().join("My Notes")), "once");
        config
            .edit_on
            .insert(NoteRef::parse("my-notes:a.md").unwrap());
        config.save(dir.path()).unwrap();
        assert_eq!(NotesConfig::load(dir.path()), config);
        std::fs::write(dir.path().join(FILE), "{broken").unwrap();
        assert_eq!(NotesConfig::load(dir.path()), NotesConfig::default());
    }

    #[test]
    fn edit_switches_follow_a_moved_folder() {
        let mut config = NotesConfig::default();
        config.edit_on.insert(NoteRef::parse("r:f/a.md").unwrap());
        config.edit_on.insert(NoteRef::parse("r:fa.md").unwrap());
        config.moved(
            &NoteRef::parse("r:f").unwrap(),
            &NoteRef::parse("r:g").unwrap(),
        );
        let on: Vec<String> = config.edit_on.iter().map(ToString::to_string).collect();
        assert_eq!(on, ["r:fa.md", "r:g/a.md"]);
    }
}
