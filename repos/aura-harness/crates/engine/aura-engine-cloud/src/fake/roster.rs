//! [`OrgRoster`] for [`FakeProvider`]: the caller and the org's members a
//! test sets.

use async_trait::async_trait;

use super::FakeProvider;
use crate::error::{CloudError, CloudResult};
use crate::roster::{OrgMember, OrgRoster};

/// The caller a fake answers `Whoami` with until a test sets another.
pub const FAKE_CALLER: &str = "user-me";

impl FakeProvider {
    /// Add `user_id` to the org as `role`, shown as `name`.
    pub fn add_member(&self, user_id: &str, name: &str, role: &str) {
        self.state.lock().members.push(OrgMember {
            user_id: user_id.to_string(),
            role: role.to_string(),
            name: name.to_string(),
        });
    }
}

#[async_trait]
impl OrgRoster for FakeProvider {
    async fn caller(&self) -> CloudResult<String> {
        self.log("Whoami".to_string());
        Ok(FAKE_CALLER.to_string())
    }

    async fn org_members(&self) -> CloudResult<Vec<OrgMember>> {
        self.log("GetOrgMembers".to_string());
        if self.refuses("GetOrgMembers") {
            return Err(CloudError::Rpc {
                op: "GetOrgMembers",
                code: "Unavailable".into(),
                message: "boxd is down".into(),
            });
        }
        Ok(self.state.lock().members.clone())
    }
}
