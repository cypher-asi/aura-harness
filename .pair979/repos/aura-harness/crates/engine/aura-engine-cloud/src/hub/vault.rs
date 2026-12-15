//! The hub's side of vault delivery (C1, [`crate::vault_sync`]): the
//! entries a new machine lists, and the tick that keeps every placed
//! agent's machine current.

use std::sync::Arc;

use aura_core_protocol::cloud::VaultEnv;

use super::{CloudHub, PlaceRequest};
use crate::vault_sync::{EntrySync, VaultDeliveries};

impl CloudHub {
    /// Deliver `vault`'s host-bound entries to cloud machines from now
    /// on.
    pub fn set_vault_deliveries(&self, vault: Arc<dyn VaultDeliveries>) {
        let install = self.placements.lock().install.clone();
        let sync = EntrySync::new(self.fleet.provider(), vault, install);
        *self.vault.lock() = Some(Arc::new(sync));
    }

    fn entry_sync(&self) -> Option<Arc<EntrySync>> {
        self.vault.lock().clone()
    }

    /// The vault entries whose delivery or removal last failed, by name.
    #[must_use]
    pub fn vault_delivery_failing(&self) -> Vec<String> {
        self.entry_sync()
            .map(|sync| sync.failing())
            .unwrap_or_default()
    }

    /// The entries `request`'s agent (`hex`) may use, set in boxd: what
    /// its new machine lists and its node exports.
    pub(super) async fn share_vault(&self, request: &PlaceRequest, hex: &str) -> Vec<VaultEnv> {
        match self.entry_sync() {
            Some(sync) => sync.ensure(&request.owner, hex).await,
            None => Vec::new(),
        }
    }

    /// Keep the secrets current, and every placed agent's machine listing
    /// and exporting the entries it may use now.
    pub(super) async fn sync_vault(&self) {
        let Some(sync) = self.entry_sync() else {
            return;
        };
        sync.tick().await;
        for (hex, placed) in self.placed() {
            let env = sync.ensure(&placed.owner(), &hex).await;
            self.fleet.set_vault_env(&hex, env);
        }
    }
}
