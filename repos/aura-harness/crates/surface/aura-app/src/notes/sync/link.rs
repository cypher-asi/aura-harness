//! Linking a root to its library: the one with the name asked for, made
//! when there is none (libraries match folders by name, as in textcat).

use super::worker::Worker;
use super::SyncEvent;
use crate::notes::Input;
use aura_store_notes::sync::{CloudError, SyncCloud};
use aura_store_notes::Root;
use aura_ui::events::SyncStatus;

impl Worker {
    /// Find or make the library called `name` for `root`, and tell the
    /// service which it is.
    pub(super) fn link(&mut self, root: &Root, name: &str) {
        let library = Some(name.to_owned());
        self.show(&root.id, library.clone(), SyncStatus::Linking);
        let Some(cloud) = self.cloud() else {
            self.show(&root.id, library, SyncStatus::SignedOut);
            return;
        };
        match cloud.create_library(name) {
            Ok(found) => {
                let event = SyncEvent::Linked {
                    root: root.id.clone(),
                    library: found.id,
                    name: found.name,
                };
                let _ = self.setup.inbox.send(Input::Synced(event));
            }
            Err(CloudError::SignedOut) => self.show(&root.id, library, SyncStatus::SignedOut),
            Err(CloudError::Offline(_)) => self.show(&root.id, library, SyncStatus::Offline),
            Err(error) => {
                let message = format!("linking the library failed: {error}");
                self.show(&root.id, None, SyncStatus::Failed { message });
            }
        }
    }
}
