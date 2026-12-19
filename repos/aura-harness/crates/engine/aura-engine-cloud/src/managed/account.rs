//! The signed-in account's own VMs, listed and destroyed by name at the
//! user's request (`/cloud machines`, `/cloud destroy-machine`).
//!
//! This only builds the requests, through the session's own ZID token
//! ([`ManagedProvider::zid_token`]); which machine may be destroyed is the
//! hub's decision ([`crate::hub::machines::account`]). No token is read
//! or formatted here.

use aura_core_auth::Owner;

use super::{CloudError, CloudResult, MachineInfo, ManagedProvider};
use crate::provider::VmProvider;

/// Whether `selected` is one of the slots of the account whose slot 0 is
/// `base`.
pub(crate) use super::bootstrap::account_slot;

/// Every account VM's name starts with this.
pub(crate) const VM_PREFIX: &str = "aura-vm-";

impl ManagedProvider {
    /// The signed-in ZID owner's slot-0 VM name, `aura-vm-` and 32 hex
    /// digits; slots 1 to 63 add `-1` to `-63`. `None` when no ZID owner
    /// is signed in.
    pub(crate) fn account_base(&self) -> Option<String> {
        let owner = self.auth.owner();
        if !matches!(owner, Owner::Zid { .. }) {
            return None;
        }
        let hash = blake3::hash(format!("aura-owner:{owner}").as_bytes()).to_hex();
        Some(format!("{VM_PREFIX}{}", &hash[..32]))
    }

    /// Every VM the API lists for the signed-in account.
    ///
    /// # Errors
    ///
    /// When the API can't be reached, refuses the session or answers
    /// something unreadable.
    pub(crate) async fn account_vms(&self) -> CloudResult<Vec<MachineInfo>> {
        let slots = self.call("vm-list", "").await?;
        Ok(slots.into_iter().map(MachineInfo::from).collect())
    }

    /// Destroy account VM `name`. Anything not named as an account VM is
    /// refused before a request is made.
    ///
    /// # Errors
    ///
    /// A name that isn't an account VM's, or the API's refusal.
    pub(crate) async fn destroy_account_vm(&self, name: &str) -> CloudResult<()> {
        if !name.starts_with(VM_PREFIX) {
            return Err(CloudError::BadState {
                machine: name.to_string(),
                state: "not an account VM".into(),
                op: "destroy it here",
            });
        }
        VmProvider::destroy(self, name).await
    }
}

#[cfg(test)]
mod tests;
