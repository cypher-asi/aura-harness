//! Delivery to cloud machines (phase C1): the hub's sync reads a
//! host-bound entry's value to set it as a boxd secret, which machines
//! hold only as a placeholder. Each read is audited as `deliver`, each
//! removal as `undeliver`, both by [`Principal::Hub`].

use super::Vault;
use crate::audit::{AuditAction, AuditEvent};
use crate::entry::CloudDelivery;
use crate::error::VaultError;
use crate::name::EntryName;
use crate::policy::{DenyReason, Principal};
use crate::rows::Batch;
use crate::value::SecretValue;

impl Vault {
    /// `name`'s value for the hub to set as a host-bound boxd secret.
    /// Only an entry whose delivery is [`CloudDelivery::HostBound`] is
    /// read; any other is refused and audited as `deny`. Which machines
    /// get the secret is the caller's to check against the entry's
    /// access.
    ///
    /// # Errors
    /// [`VaultError::NotFound`], [`VaultError::Denied`], a value that
    /// doesn't open, and store failures.
    pub fn deliver(&self, name: &EntryName) -> Result<SecretValue, VaultError> {
        let _guard = self.lock();
        let meta = self.require(name)?;
        if !matches!(meta.cloud, CloudDelivery::HostBound { .. }) {
            return Err(self.deny(name, &Principal::Hub, DenyReason::NotDeliverable));
        }
        let value = self.open_value(&meta)?;
        if !self.read_only {
            let event = AuditEvent::new(
                AuditAction::Deliver,
                Some(name),
                &Principal::Hub,
                self.now_ms(),
            )
            .fingerprint(&meta.fingerprint);
            self.commit(Batch::default(), event)?;
        }
        Ok(value)
    }

    /// Record that `name`'s boxd secret was removed from cloud machines.
    ///
    /// # Errors
    /// Store failures, or a vault opened read-only.
    pub fn note_undelivered(&self, name: &EntryName) -> Result<(), VaultError> {
        let _guard = self.lock();
        let event = AuditEvent::new(
            AuditAction::Undeliver,
            Some(name),
            &Principal::Hub,
            self.now_ms(),
        );
        self.commit(Batch::default(), event).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use crate::audit::{AuditAction, AuditFilter};
    use crate::clock::FixedClock;
    use crate::entry::{CloudDelivery, NewMeta};
    use crate::error::VaultError;
    use crate::name::EntryName;
    use crate::policy::Principal;
    use crate::value::SecretValue;
    use crate::vault::Vault;
    use std::sync::Arc;

    #[test]
    fn only_a_host_bound_entry_is_delivered_and_both_ways_are_audited() {
        let vault = Vault::in_memory(Arc::new(FixedClock::new(1_000)));
        let name = EntryName::new("render.transfer").unwrap();
        let value = SecretValue::token("rt_1", None);
        vault
            .put(&name, &value, NewMeta::default(), &Principal::User)
            .unwrap();
        let refused = vault.deliver(&name).unwrap_err();
        assert!(matches!(refused, VaultError::Denied { .. }), "{refused}");
        let bound = NewMeta {
            cloud: CloudDelivery::HostBound {
                env: "RENDER_TRANSFER".to_string(),
                hosts: vec!["render.x.io".to_string()],
            },
            ..NewMeta::default()
        };
        vault.update(&name, bound, &Principal::User).unwrap();
        assert_eq!(vault.deliver(&name).unwrap().expose(), "rt_1");
        vault.note_undelivered(&name).unwrap();
        let actions: Vec<AuditAction> = vault
            .audit(&AuditFilter::default())
            .unwrap()
            .iter()
            .map(|event| event.action)
            .collect();
        assert_eq!(
            actions[..3],
            [
                AuditAction::Undeliver,
                AuditAction::Deliver,
                AuditAction::Update
            ]
        );
    }
}
