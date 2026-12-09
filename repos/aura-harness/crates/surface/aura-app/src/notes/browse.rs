//! Browsing: the roots, a folder, Recent, people, topics and agents,
//! search, Details, and the Notes area of Settings.

use super::service::{now_ms, Service};
use aura_core_notes::settings::NotesSettings;
use aura_core_notes::{EntityKey, EntityKind, EntityRecord, NotePath, NoteRef, RootId};
use aura_store_notes::tree::{list, recent, search_contents, walk};
use aura_ui::events::{EntityDetail, NotesSearch, NotesUpdate, RootView};
use std::path::PathBuf;

/// Notes in Recent.
const RECENT: usize = 10;
/// Most results of each kind a search gives.
const SEARCH_LIMIT: usize = 20;

impl Service {
    /// Notes came to the front.
    pub(super) fn open_app(&mut self) -> Result<(), String> {
        if !self.config.settings.textcat_offered && self.offer_textcat() {
            return Ok(());
        }
        if self.config.roots.is_empty() {
            self.add_default_root()?;
        }
        if self.watcher_missing() {
            self.start_watcher();
        }
        self.send_roots();
        self.to_sync(super::sync::SyncInput::Show);
        self.send(NotesUpdate::SetSettings(self.config.settings.clone()));
        self.ensure_indexed();
        self.send(NotesUpdate::SetRecent(recent(&self.roots, RECENT)));
        self.send(NotesUpdate::SetEntities(self.index.entities(None)));
        Ok(())
    }

    fn watcher_missing(&self) -> bool {
        !self.roots.all().is_empty() && !self.has_watcher()
    }

    fn add_default_root(&mut self) -> Result<(), String> {
        let Some(dir) = self.paths.default_root.clone() else {
            return Ok(());
        };
        std::fs::create_dir_all(&dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
        self.config.add_root(dir);
        self.roots_changed()
    }

    pub(super) fn send_roots(&self) {
        let roots = self
            .roots
            .all()
            .iter()
            .map(|root| RootView {
                id: root.id.clone(),
                name: root.name.clone(),
                dir: root.dir.clone(),
            })
            .collect();
        self.send(NotesUpdate::SetRoots(roots));
    }

    /// Read every root into the index once.
    pub(super) fn ensure_indexed(&mut self) {
        if self.indexed {
            return;
        }
        let started = std::time::Instant::now();
        let mut read = 0;
        for root in self.roots.all() {
            read += self.index.scan_root(root);
        }
        self.indexed = true;
        tracing::info!(read, ms = started.elapsed().as_millis(), "notes indexed");
    }

    pub(super) fn list_folder(
        &self,
        root: &RootId,
        folder: Option<&NotePath>,
    ) -> Result<(), String> {
        let entries = list(self.roots.get(root).map_err(|e| e.to_string())?, folder)
            .map_err(|e| e.to_string())?;
        self.send(NotesUpdate::Folder {
            root: root.clone(),
            folder: folder.cloned(),
            entries,
        });
        Ok(())
    }

    pub(super) fn search(&mut self, query: String) {
        self.ensure_indexed();
        let mut names: Vec<(u32, NoteRef)> = self
            .roots
            .all()
            .iter()
            .flat_map(|root| {
                walk(root)
                    .into_iter()
                    .map(|entry| NoteRef::new(root.id.clone(), entry.path))
            })
            .filter_map(|note| {
                aura_core_notes::search::score(&query, note.path.file_name()).map(|s| (s, note))
            })
            .collect();
        names.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let found = NotesSearch {
            names: names
                .into_iter()
                .take(SEARCH_LIMIT)
                .map(|(_, n)| n)
                .collect(),
            entities: self.index.search_labels(&query, SEARCH_LIMIT),
            contents: search_contents(&self.roots, &query, SEARCH_LIMIT),
            query,
        };
        self.send(NotesUpdate::Search(Box::new(found)));
    }

    pub(super) fn entity(&mut self, key: EntityKey) -> Result<(), String> {
        self.ensure_indexed();
        let record = match &self.db {
            Some(db) => db.entities.get(&key).map_err(|e| e.to_string())?,
            None => None,
        };
        let summary = self
            .index
            .entities(Some(key.kind))
            .into_iter()
            .find(|e| e.key == key);
        let directives = if key.kind == EntityKind::Agent {
            self.index.directives_to(&key.canonical)
        } else {
            Vec::new()
        };
        let detail = EntityDetail {
            backlinks: self.index.backlinks(&key),
            key,
            summary,
            record,
            directives,
        };
        self.send(NotesUpdate::Entity(Box::new(detail)));
        Ok(())
    }

    pub(super) fn save_entity(&mut self, record: &EntityRecord) -> Result<(), String> {
        let db = self.db.as_ref().ok_or("Details need the agent database")?;
        let mut record = record.clone();
        record.updated_ms = now_ms();
        db.entities.put(&record).map_err(|e| e.to_string())?;
        self.entity(record.key)
    }

    pub(super) fn set_settings(&mut self, settings: NotesSettings) -> Result<(), String> {
        let offered = self.config.settings.textcat_offered;
        self.config.settings = NotesSettings {
            textcat_offered: offered,
            ..settings
        };
        self.config.save(&self.paths.dir)?;
        self.send(NotesUpdate::SetSettings(self.config.settings.clone()));
        Ok(())
    }

    pub(super) fn set_edit_switch(&mut self, note: NoteRef, on: bool) -> Result<(), String> {
        if on {
            self.config.edit_on.insert(note.clone());
        } else {
            self.config.edit_on.remove(&note);
        }
        self.config_changed()?;
        self.send(NotesUpdate::EditSwitch { note, on });
        Ok(())
    }

    /// Whether the sidekick may edit `note`.
    pub(super) fn may_edit(&self, note: &NoteRef) -> bool {
        self.config.edit_on.contains(note)
    }

    pub(super) fn add_root(&mut self, dir: PathBuf) -> Result<(), String> {
        if !dir.is_dir() {
            return Err(format!("{} is not a folder", dir.display()));
        }
        if !self.config.add_root(dir) {
            return Err("That folder is in Notes already".to_owned());
        }
        self.roots_changed()
    }

    pub(super) fn remove_root(&mut self, id: &RootId) -> Result<(), String> {
        self.save_due(true);
        self.open.retain(|note, _| &note.root != id);
        self.config.roots.retain(|root| &root.id != id);
        self.config.sync.remove(id.as_str());
        self.index.remove_root(id);
        self.roots_changed()
    }
}
