//! Whether a hub may be made or woken for a caller: no other user's hub
//! runs in the boxd account aura-api's key belongs to
//! ([`CloudHubs::admit`]), and which machines may hold the builds a
//! database-pool runner fetches ([`Vm::is_build_holder`]).
//!
//! # Invariants
//!
//! - A hub runs only the release CI published, restored from its boxd
//!   snapshot; nothing a caller names is fetched.
//! - A hub runs only while it is the org's only user's hub, until an org
//!   per user or label-scoped keys (`docs/cloud-isolation.md` §4).
//! - Ownership of a build holder is boxd's private/shared line
//!   (`aura-in-the-cloud.md` C33): boxd shows a private machine only to
//!   its owner, so a private holder aura-api's key sees is that account's
//!   own. A shared machine may be any org member's, so it is refused.

use super::boxd::{Vm, LABEL_ROLE, LABEL_USER, ROLE_BUILD_PROVIDER, ROLE_HUB, ROLE_QUEUE_RUNNER};
use super::{CloudHubs, MakeError, Owner};

impl CloudHubs {
    /// Check that `owner`'s hub may be made or woken.
    ///
    /// # Errors
    /// [`MakeError::OrgShared`] when another user's hub runs there,
    /// [`MakeError::Boxd`] when boxd can't say.
    pub(super) async fn admit(&self, owner: &Owner<'_>) -> Result<(), MakeError> {
        let user = owner.tenant.user_id.to_string();
        let hubs = self.boxd.list(&[(LABEL_ROLE, ROLE_HUB)]).await?;
        match hubs.iter().find(|vm| is_other_users_hub(vm, &user)) {
            Some(other) => Err(MakeError::OrgShared(other.name.clone())),
            None => Ok(()),
        }
    }
}

fn holder_refusal(vm: &Vm) -> Result<(), String> {
    if vm.shared {
        return Err(
            "A shared holder may be another member's machine. A private server holder is required."
                .into(),
        );
    }
    let holds_builds = vm.has_label(LABEL_ROLE, ROLE_BUILD_PROVIDER)
        || vm.has_label(LABEL_ROLE, ROLE_QUEUE_RUNNER);
    if !holds_builds {
        return Err("The release holder is not a build provider or merge queue runner.".into());
    }
    Ok(())
}

/// Whether `vm` is a hub aura-api made for a user other than `user`. A
/// hub without the user label wasn't made here (one from before hubs
/// moved to Aura's account), so it names no other user.
fn is_other_users_hub(vm: &Vm, user: &str) -> bool {
    vm.labels
        .get(LABEL_USER)
        .is_some_and(|owner| owner.as_str() != user)
}

impl Vm {
    /// Whether this visible machine meets the private build holder policy.
    #[must_use]
    pub fn is_build_holder(&self) -> bool {
        holder_refusal(self).is_ok()
    }
}
