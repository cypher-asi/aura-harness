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
    /// Start checks every member reservation and every unbound legacy row
    /// before allocating. Only the original, unreserved primary can appear
    /// in vm-list without a reservation. Check that one name directly.
    /// A handback must still account for its exact (possibly retired) name.
    pub(crate) async fn placement_blocker(
        &self,
        owner: &Owner,
        retained: Option<&str>,
        agent: &str,
    ) -> CloudResult<Option<String>> {
        self.check_placement_owner(owner)?;
        let inventory = if retained.is_some() {
            if self.grant_backed() {
                return Err(CloudError::Auth(
                    "Sign in on the desktop as the owner of the retained machine.".into(),
                ));
            }
            self.call("list", "").await?
        } else if self.uses_launches().await? {
            self.check_placement_owner(owner)?;
            let primary = self.account_base().ok_or_else(|| super::invalid("get"))?;
            let slots = self.call("get", &primary).await?;
            if slots.len() > 1 || slots.iter().any(|slot| slot.name != primary) {
                return Err(super::invalid("get"));
            }
            slots
        } else {
            self.call("vm-list", "").await?
        };
        self.check_placement_owner(owner)?;
        for vm in inventory {
            if retained == Some(vm.name.as_str()) {
                return Ok(Some(vm.name));
            }
            if vm.labels.get(crate::names::LABEL_AGENT).map(String::as_str) != Some(agent) {
                continue;
            }
            // Only Start can distinguish a live owner from a failed launch
            // awaiting cleanup. Unknown or legacy machines still block.
            if !self.reserved_slot(&vm) || !self.uses_launches().await? {
                return Ok(Some(vm.name));
            }
            self.check_placement_owner(owner)?;
        }
        Ok(None)
    }

    pub(crate) fn check_placement_owner(&self, owner: &Owner) -> CloudResult<()> {
        if !matches!(owner, Owner::Zid { .. }) || self.owner() != *owner {
            return Err(CloudError::Auth(
                "Sign in as the owner of this cloud placement and try again.".into(),
            ));
        }
        Ok(())
    }

    fn reserved_slot(&self, vm: &super::Slot) -> bool {
        self.account_base()
            .is_some_and(|base| account_slot(&base, &vm.name))
            && vm.labels.get("aura.managed").map(String::as_str) == Some("image-v1")
            && vm.labels.get(crate::names::LABEL_ROLE).map(String::as_str)
                == Some(crate::names::ROLE_AGENT)
            && vm
                .labels
                .get("aura.generation")
                .is_some_and(|id| crate::build_cache::is_sha256(id))
    }

    /// The signed-in ZID owner's slot-0 VM name, `aura-vm-` and 32 hex
    /// digits. Other slots append their ordinal. `None` when no ZID owner
    /// is signed in.
    pub(crate) fn account_base(&self) -> Option<String> {
        let owner = self.owner();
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
