//! Whether a hub may run the build a caller named: its holder is a
//! shared build provider or merge queue runner of the org, and no other
//! user's hub runs there ([`CloudHubs::admit`]).
//!
//! # Invariants
//!
//! - The holder's address is read from boxd, never taken from the
//!   caller: a hub's machine fetches only from a build holder of Aura's
//!   org.
//! - A hub runs a build its user chose only while it is the org's only
//!   user's hub. Its `org`-kind key reaches every shared machine of the
//!   org (`docs/cloud-isolation.md` §4), so a second user's hub is
//!   refused until an org per user or label-scoped keys.

use super::boxd::{Vm, LABEL_ROLE, LABEL_USER, ROLE_BUILD_PROVIDER, ROLE_HUB, ROLE_QUEUE_RUNNER};
use super::steps::StepError;
use super::{CloudBuildSource, CloudHubs, MakeError, Owner};

impl CloudHubs {
    /// Check that `owner`'s hub may run `build`.
    ///
    /// # Errors
    /// [`MakeError::BuildRefused`] when a value isn't plain or the holder
    /// isn't a build holder of the org, [`MakeError::OrgShared`] when
    /// another user's hub runs there, [`MakeError::Boxd`] when boxd
    /// can't say.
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

    /// The build holder called `name`, checked to be one.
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
                "boxd has no machine {name} in Aura's org to fetch the build from"
            ))
        })?;
        holder_refusal(&vm).map_err(|why| StepError::Fatal(why.to_string()))?;
        Ok(vm)
    }
}

/// Why a holder boxd keeps from aura-api's key can't serve a hub: a
/// machine private to the desktop's boxd user, as a desktop makes its
/// build provider and runners, is out of the central key's reach.
fn out_of_reach(name: &str) -> String {
    format!(
        "aura-api's boxd key can't see {name}: the build's holder must be a build provider or \
         merge queue runner shared with Aura's boxd org, and {name} is private to its maker or \
         in another org"
    )
}

/// Why `vm` can't serve a hub its build, if it can't.
fn holder_refusal(vm: &Vm) -> Result<(), &'static str> {
    if !vm.shared {
        return Err("the build's holder isn't shared with Aura's org");
    }
    let holds_builds = vm.has_label(LABEL_ROLE, ROLE_BUILD_PROVIDER)
        || vm.has_label(LABEL_ROLE, ROLE_QUEUE_RUNNER);
    if !holds_builds {
        return Err("the build's holder isn't a build provider or merge queue runner");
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
