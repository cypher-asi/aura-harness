//! Whether a hub may run the build a caller named: its holder is a
//! private build provider or merge queue runner of the boxd account
//! aura-api's key belongs to, and no other user's hub runs there
//! ([`CloudHubs::admit`]).
//!
//! # Invariants
//!
//! - The holder's address is read from boxd, never taken from the
//!   caller: a hub's machine fetches only from a build holder aura-api's
//!   boxd account owns.
//! - Ownership is boxd's private/shared line (`aura-in-the-cloud.md`
//!   C33): boxd shows a private machine only to its owner (an org admin
//!   sees a billing line, never the machine), so a private holder aura-api's
//!   key sees is that account's own. A shared machine may be any org
//!   member's, and `GetVm` names no owner, so a shared holder is refused.
//! - A hub runs a build its user chose only while it is the org's only
//!   user's hub, until an org per user or label-scoped keys
//!   (`docs/cloud-isolation.md` §4).

use super::boxd::{Vm, LABEL_ROLE, LABEL_USER, ROLE_BUILD_PROVIDER, ROLE_HUB, ROLE_QUEUE_RUNNER};
use super::steps::StepError;
use super::{CloudBuildSource, CloudHubs, MakeError, Owner};

impl CloudHubs {
    /// Check that `owner`'s hub may run `build`.
    ///
    /// # Errors
    /// [`MakeError::BuildRefused`] when a value isn't plain or the holder
    /// isn't a build holder of aura-api's boxd account,
    /// [`MakeError::OrgShared`] when another user's hub runs there,
    /// [`MakeError::Boxd`] when boxd can't say.
    pub(super) async fn admit(
        &self,
        owner: &Owner<'_>,
        build: &CloudBuildSource,
    ) -> Result<(), MakeError> {
        build.check().map_err(MakeError::BuildRefused)?;
        self.holder_vm(&build.holder)
            .await
            .map_err(|error| match error {
                StepError::Fatal(why) => MakeError::BuildRefused(why),
                StepError::Transient(why) => MakeError::Boxd {
                    why,
                    transient: true,
                },
            })?;
        let user = owner.tenant.user_id.to_string();
        let hubs = self.boxd.list(&[(LABEL_ROLE, ROLE_HUB)]).await?;
        match hubs.iter().find(|vm| is_other_users_hub(vm, &user)) {
            Some(other) => Err(MakeError::OrgShared(other.name.clone())),
            None => Ok(()),
        }
    }

    /// The build holder called `name`, checked to be one of aura-api's
    /// boxd account.
    pub(super) async fn holder_vm(&self, name: &str) -> Result<Vm, StepError> {
        let vm = match self.boxd.get(name).await {
            Ok(vm) => vm,
            Err(error) if error.is_out_of_reach() => {
                return Err(StepError::Fatal(out_of_reach(name)));
            }
            Err(error) => return Err(error.into()),
        };
        let vm = vm.ok_or_else(|| {
            StepError::Fatal(format!(
                "boxd has no machine {name} that aura-api's boxd account can see to fetch the \
                 build from"
            ))
        })?;
        holder_refusal(&vm).map_err(StepError::Fatal)?;
        Ok(vm)
    }
}

/// Why a holder boxd keeps from aura-api's key can't serve a hub: a
/// machine private to another boxd account is out of its reach.
fn out_of_reach(name: &str) -> String {
    format!(
        "aura-api's boxd key can't see {name}: the build's holder must be a build provider or \
         merge queue runner of the boxd account aura-api's BOXD_API_KEY belongs to (the account \
         whose desktop holds the builds), and {name} belongs to another account"
    )
}

/// Why `vm` can't serve a hub its build, if it can't.
fn holder_refusal(vm: &Vm) -> Result<(), String> {
    if vm.shared {
        return Err(format!(
            "the build's holder {} is shared with the org, so it may be another member's \
             machine; aura-api takes a build only from a private holder of its own boxd account",
            vm.name
        ));
    }
    let holds_builds = vm.has_label(LABEL_ROLE, ROLE_BUILD_PROVIDER)
        || vm.has_label(LABEL_ROLE, ROLE_QUEUE_RUNNER);
    if !holds_builds {
        return Err(format!(
            "the build's holder {} isn't a build provider or merge queue runner",
            vm.name
        ));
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
