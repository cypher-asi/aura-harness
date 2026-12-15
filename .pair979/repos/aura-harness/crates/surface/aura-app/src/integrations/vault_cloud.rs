//! The vault as cloud machines get it (`docs/render-network-and-vault.md`,
//! C1): [`VaultDeliveries`] over the app's [`Vault`], which the cloud hub's
//! [`aura_engine_cloud::vault_sync::EntrySync`] reads. Values are read
//! only through [`Vault::deliver`], which refuses an entry that isn't
//! host-bound and audits each read.

use aura_engine_cloud::vault_sync::{DeliveryEntry, VaultDeliveries};
use aura_store_vault::{CloudDelivery, EntryName, Vault};
use std::sync::Arc;
use tracing::warn;
use zeroize::Zeroizing;

/// The app's vault, for the cloud hub.
pub(super) struct VaultDelivery(pub(super) Arc<Vault>);

impl VaultDeliveries for VaultDelivery {
    fn host_bound(&self) -> Result<Vec<DeliveryEntry>, String> {
        let entries = self.0.list().map_err(|e| e.to_string())?;
        Ok(entries
            .into_iter()
            .filter_map(|meta| match meta.cloud {
                CloudDelivery::HostBound { env, hosts } => Some(DeliveryEntry {
                    name: meta.name.to_string(),
                    env,
                    hosts,
                    fingerprint: meta.fingerprint,
                    access: meta.policy.access,
                }),
                CloudDelivery::Never | CloudDelivery::Proxy => None,
            })
            .collect())
    }

    fn value(&self, name: &str) -> Result<Zeroizing<String>, String> {
        let name = EntryName::new(name).map_err(|e| e.to_string())?;
        let value = self.0.deliver(&name).map_err(|e| e.to_string())?;
        Ok(Zeroizing::new(value.expose().to_string()))
    }

    fn undelivered(&self, name: &str) {
        let noted = EntryName::new(name).and_then(|name| self.0.note_undelivered(&name));
        if let Err(why) = noted {
            warn!(entry = name, %why, "couldn't audit a vault entry taken back from cloud machines");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_store_vault::{NewMeta, Principal, SecretValue, SystemClock};

    #[test]
    fn only_host_bound_entries_are_offered_and_read() {
        let vault = Arc::new(Vault::in_memory(Arc::new(SystemClock)));
        let kept = EntryName::new("local.only").unwrap();
        let sent = EntryName::new("render.transfer").unwrap();
        let value = SecretValue::token("rt_1", None);
        vault
            .put(&kept, &value, NewMeta::default(), &Principal::User)
            .unwrap();
        let bound = NewMeta {
            cloud: CloudDelivery::HostBound {
                env: "RENDER_TRANSFER".to_string(),
                hosts: vec!["render.x.io".to_string()],
            },
            ..NewMeta::default()
        };
        vault.put(&sent, &value, bound, &Principal::User).unwrap();
        let delivery = VaultDelivery(Arc::clone(&vault));
        let offered = delivery.host_bound().unwrap();
        assert_eq!(offered.len(), 1);
        assert_eq!(
            (offered[0].name.as_str(), offered[0].env.as_str()),
            ("render.transfer", "RENDER_TRANSFER")
        );
        assert_eq!(delivery.value("render.transfer").unwrap().as_str(), "rt_1");
        assert!(
            delivery.value("local.only").is_err(),
            "never a local-only entry"
        );
    }
}
