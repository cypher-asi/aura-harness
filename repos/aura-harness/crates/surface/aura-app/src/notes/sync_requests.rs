//! The service's side of sync: the per-root switch, the token, and what
//! the worker reports back (`sync/`).

use super::config::SyncLink;
use super::service::{log, Service};
use super::sync::{device_name, Linked, SyncEvent, SyncHandle, SyncInput, WorkerSetup};
use aura_core_notes::RootId;
use aura_store_notes::sync::naming::library_name;
use aura_ui::events::{NotesUpdate, RootSync, SyncStatus};

impl Service {
    /// Start the sync worker with the roots that sync.
    pub(super) fn start_sync(&mut self) {
        let setup = WorkerSetup {
            state_dir: self.paths.dir.join("sync"),
            trash_dir: self.paths.trash.clone(),
            device_id: self.config.device_id(&self.paths.dir),
            device_name: device_name(),
            base_url: self.paths.cloud_url.clone(),
            commands: self.commands.clone(),
            inbox: self.inbox.clone(),
        };
        self.sync = SyncHandle::start(setup).map_err(log("notes sync")).ok();
        self.sync_roots();
    }

    /// Tell the worker `input`.
    pub(super) fn to_sync(&self, input: SyncInput) {
        if let Some(sync) = &self.sync {
            sync.send(input);
        }
    }

    /// Tell the worker which roots sync now.
    pub(super) fn sync_roots(&self) {
        let linked = self
            .roots
            .all()
            .iter()
            .filter_map(|root| {
                let link = self.config.sync.get(root.id.as_str())?;
                Some(Linked {
                    root: root.clone(),
                    library: link.library.clone(),
                    name: link.name.clone(),
                })
            })
            .collect();
        self.to_sync(SyncInput::Roots(linked));
    }

    /// Turn `root`'s sync on, in the library called `library` (the
    /// folder's name when `None`).
    pub(super) fn set_sync(&self, root: &RootId, library: Option<&str>) -> Result<(), String> {
        let root = self.roots.get(root).map_err(|e| e.to_string())?.clone();
        let name = library_name(library.unwrap_or(&root.name))
            .ok_or_else(|| "A library name is 1 to 120 characters, without / or \\".to_owned())?;
        if self.sync.is_none() {
            return Err("Sync isn't running".to_owned());
        }
        self.to_sync(SyncInput::Link { root, name });
        Ok(())
    }

    /// Turn `root`'s sync off; its files and cloud library stay.
    pub(super) fn stop_sync(&mut self, root: &RootId) -> Result<(), String> {
        self.config.sync.remove(root.as_str());
        self.config.save(&self.paths.dir)?;
        self.sync_roots();
        self.send_sync(root, None, SyncStatus::Off);
        Ok(())
    }

    /// What the worker reported.
    pub(super) fn synced(&mut self, event: SyncEvent) {
        let result = match event {
            SyncEvent::Linked {
                root,
                library,
                name,
            } => self.linked(&root, library, name),
            SyncEvent::Gone(root) => {
                self.config.sync.remove(root.as_str());
                self.config.save(&self.paths.dir)
            }
        };
        match result {
            Ok(()) => self.sync_roots(),
            Err(message) => self.send(NotesUpdate::Failed { message }),
        }
    }

    fn linked(&mut self, root: &RootId, library: String, name: String) -> Result<(), String> {
        let taken = self
            .config
            .sync
            .iter()
            .any(|(other, link)| other != root.as_str() && link.library == library);
        if taken {
            self.send_sync(root, None, SyncStatus::Off);
            return Err(format!(
                "Another folder syncs with the library {name} already"
            ));
        }
        self.config
            .sync
            .insert(root.as_str().to_owned(), SyncLink { library, name });
        self.config.save(&self.paths.dir)
    }

    fn send_sync(&self, root: &RootId, library: Option<String>, state: SyncStatus) {
        self.send(NotesUpdate::Sync(RootSync {
            root: root.clone(),
            library,
            state,
        }));
    }
}
