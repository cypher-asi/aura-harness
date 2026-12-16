//! Refusals decided outside an entry's policy: an integration's own
//! Access setting, or an integration that doesn't run its tools for
//! cloud agents (phase C2). The vault audits them as `deny` like its own.

use super::Vault;
use crate::error::VaultError;
use crate::name::EntryName;
use crate::policy::{DenyReason, UseContext};

impl Vault {
    /// Refuse `context` the entry `name` for `reason`, and audit it as
    /// `deny`. The entry need not exist: a refused call is recorded
    /// either way. Returns the [`VaultError::Denied`] to hand back.
    pub fn refuse(&self, name: &EntryName, context: &UseContext, reason: DenyReason) -> VaultError {
        let _guard = self.lock();
        self.deny(name, &context.principal(), reason)
    }
}

#[cfg(test)]
mod tests {
    use crate::audit::{AuditAction, AuditFilter};
    use crate::clock::FixedClock;
    use crate::entry::NewMeta;
    use crate::error::VaultError;
    use crate::name::EntryName;
    use crate::policy::{DenyReason, Principal, UseContext};
    use crate::value::SecretValue;
    use crate::vault::Vault;
    use std::sync::Arc;

    fn vault_with(name: &EntryName) -> Vault {
        let vault = Vault::in_memory(Arc::new(FixedClock::new(1_000)));
        let value = SecretValue::api_key("rp_1");
        vault
            .put(name, &value, NewMeta::default(), &Principal::User)
            .unwrap();
        vault
    }

    #[test]
    fn a_refusal_from_outside_the_policy_is_audited_as_deny() {
        let name = EntryName::integration("runpod").unwrap();
        let vault = vault_with(&name);
        let call = UseContext::for_agent("runpod", "aa", None).from_cloud();
        let error = vault.refuse(&name, &call, DenyReason::NotForCloud);
        assert!(matches!(
            error,
            VaultError::Denied {
                reason: DenyReason::NotForCloud,
                ..
            }
        ));
        let newest = &vault.audit(&AuditFilter::default()).unwrap()[0];
        assert_eq!(newest.action, AuditAction::Deny);
        assert_eq!(newest.reason, Some(DenyReason::NotForCloud));
        assert_eq!(newest.principal, call.principal());
    }

    #[test]
    fn cloud_uses_are_counted_apart_from_local_ones() {
        let name = EntryName::integration("runpod").unwrap();
        let vault = vault_with(&name);
        let local = UseContext::for_agent("runpod", "aa", None);
        let cloud = local.clone().from_cloud();
        for context in [&local, &cloud, &cloud] {
            vault.use_secret(&name, context).unwrap();
        }
        let uses: Vec<(Principal, u32)> = vault
            .audit(&AuditFilter::default())
            .unwrap()
            .into_iter()
            .filter(|event| event.action == AuditAction::Use)
            .map(|event| (event.principal, event.count))
            .collect();
        assert_eq!(uses.len(), 2, "{uses:?}");
        assert!(uses.contains(&(cloud.principal(), 2)));
        assert!(uses.contains(&(local.principal(), 1)));
    }

    #[test]
    fn a_cloud_principal_round_trips_and_older_rows_read_as_local() {
        let cloud = UseContext::for_agent("runpod", "aa", Some("c"))
            .from_cloud()
            .principal();
        let json = serde_json::to_string(&cloud).unwrap();
        assert_eq!(serde_json::from_str::<Principal>(&json).unwrap(), cloud);
        assert_eq!(
            cloud.to_string(),
            "runpod for agent aa from its cloud machine"
        );

        let older = r#"{"kind":"integration","id":"runpod","agent":"aa","channel":null}"#;
        let local = serde_json::from_str::<Principal>(older).unwrap();
        assert_eq!(
            local,
            UseContext::for_agent("runpod", "aa", None).principal()
        );
        let json = serde_json::to_string(&local).unwrap();
        assert!(!json.contains("cloud"), "{json}");
    }
}
