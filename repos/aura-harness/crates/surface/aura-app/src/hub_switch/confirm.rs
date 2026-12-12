//! [`ShownConfirm`]: the user's yes, given in the app to an offer that
//! named what the review found then. The run goes on only when it finds
//! nothing the offer didn't name.

use aura_engine_cloud::hub_host::activate::{ConfirmExposure, Exposure};

/// Why a run stops when boxd names more than the user was shown.
pub const NEW_SINCE_SHOWN: &str = "boxd now names more than you were shown";

/// The offer the user confirmed by flipping the switch again.
#[derive(Debug, Clone)]
pub struct ShownConfirm {
    shown: Exposure,
}

impl ShownConfirm {
    /// The user's yes to `shown`.
    #[must_use]
    pub const fn new(shown: Exposure) -> Self {
        Self { shown }
    }

    /// What `found` names that the offer didn't, one line each.
    fn unshown(&self, found: &Exposure) -> Vec<String> {
        let members = found
            .members
            .iter()
            .filter(|member| !self.shown.members.iter().any(|m| m.id == member.id))
            .map(aura_engine_cloud::roster::OrgMember::describe);
        let machines = found
            .machines
            .iter()
            .filter(|machine| !self.shown.machines.iter().any(|m| m.name == machine.name))
            .map(|machine| format!("machine {}", machine.name));
        members.chain(machines).collect()
    }
}

#[async_trait::async_trait]
impl ConfirmExposure for ShownConfirm {
    async fn confirm(&self, exposure: &Exposure) -> Result<(), String> {
        let unshown = self.unshown(exposure);
        if unshown.is_empty() {
            return Ok(());
        }
        Err(format!(
            "{NEW_SINCE_SHOWN} ({}). Flip the switch to the cloud again to see the list",
            unshown.join(", ")
        ))
    }
}
