//! [`OrgRoster`] for [`BoxdProvider`] on boxd's home endpoint, in the
//! org it places machines in (`BOXD_ORG`, else the key's own).
//!
//! The one place the cloud engine reads boxd's own user ids and display
//! names (allowlisted in the `§cloud` band of
//! `scripts/check_invariants.sh`). They are boxd's roster, shown to the
//! user at activation's review: never sent back to boxd, put in a label
//! or a secret's name, or logged.

use async_trait::async_trait;

use super::{BoxdProvider, CALL_TIMEOUT};
use crate::error::CloudResult;
use crate::proto;
use crate::roster::{OrgMember, OrgRoster};

#[async_trait]
impl OrgRoster for BoxdProvider {
    async fn caller(&self) -> CloudResult<String> {
        let answer = self
            .unary(
                "Whoami",
                &self.home(),
                proto::WhoamiRequest {},
                CALL_TIMEOUT,
                |mut c, r| async move { c.whoami(r).await },
            )
            .await?;
        Ok(answer.user_id)
    }

    async fn org_members(&self) -> CloudResult<Vec<OrgMember>> {
        let message = proto::GetOrgMembersRequest {
            org_id: self.org.clone(),
        };
        let answer = self
            .unary(
                "GetOrgMembers",
                &self.home(),
                message,
                CALL_TIMEOUT,
                |mut c, r| async move { c.get_org_members(r).await },
            )
            .await?;
        Ok(answer.members.into_iter().map(member).collect())
    }
}

/// A roster entry as [`OrgMember`]: its display name, else its GitHub
/// username.
fn member(info: proto::OrgMemberInfo) -> OrgMember {
    let name = if info.display_name.is_empty() {
        info.github_username
    } else {
        info.display_name
    };
    OrgMember {
        id: info.user_id,
        role: info.role,
        name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_member_is_named_by_display_name_then_github() {
        let info = |display: &str, github: &str| proto::OrgMemberInfo {
            user_id: "u-1".into(),
            role: "member".into(),
            display_name: display.into(),
            github_username: github.into(),
        };
        assert_eq!(member(info("Ada", "ada-gh")).name, "Ada");
        assert_eq!(member(info("", "ada-gh")).name, "ada-gh");
        assert_eq!(member(info("", "")).name, "");
    }
}
